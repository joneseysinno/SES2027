//! What a drawing is made of: parts, weld beads and zones, each carrying a
//! signed distance field.
//!
//! There is no sheet, no line work and no layer here. A drafted view, a
//! cut list or a weld map is a *query* over these records (see `relate`),
//! not a second copy of the geometry that can drift out of step.

use serde::{Deserialize, Serialize};

use crate::geom::*;
use crate::sdf::Shape;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Assembly {
    pub name: String,
    /// "in" or "mm". Every length in the assembly uses it.
    pub units: String,
    /// Where the origin is and which way the axes point, in words.
    #[serde(default)]
    pub datum: String,
    #[serde(default)]
    pub source: String,
    pub parts: Vec<Part>,
    #[serde(default)]
    pub beads: Vec<Bead>,
    #[serde(default)]
    pub zones: Vec<Zone>,
}

/// One fabricated piece with a piece mark.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Part {
    /// Piece mark, unique in the assembly ("P1", "P5-N3").
    pub mark: String,
    pub name: String,
    /// What the part does: web, flange, cheek, doubler, stiffener, pin ...
    /// Free text; it seeds AI retrieval ("show me other cheek plates").
    pub role: String,
    #[serde(default)]
    pub material: String,
    #[serde(default)]
    pub source: String,
    pub shape: Shape,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BeadKind {
    Fillet,
}

/// A weld bead: a triangular prism along its root line. Which parts it joins
/// is not stored; it is found from the fields (`relate::link_beads`), so a
/// moved plate can never leave a stale "welds A to B" record behind.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bead {
    pub mark: String,
    pub kind: BeadKind,
    /// Leg size.
    pub leg: f64,
    /// Start and end of the root (the corner the weld fills).
    pub root: [V3; 2],
    /// The two toes at the start end of the bead.
    pub toes: [V3; 2],
    #[serde(default)]
    pub source: String,
}

impl Bead {
    pub fn length(&self) -> f64 {
        len(sub(self.root[1], self.root[0]))
    }

    /// The bead as a field: its triangular section extruded along the root.
    pub fn shape(&self) -> Shape {
        let a = self.root[0];
        let n = normalize(sub(self.root[1], a));
        let flat = |t: V3| {
            let d = sub(t, a);
            sub(d, scale(n, dot(d, n)))
        };
        let t1 = flat(self.toes[0]);
        let t2 = flat(self.toes[1]);
        let u = normalize(t1);
        let mut v = normalize(cross(n, u));
        if dot(t2, v) < 0.0 {
            v = scale(v, -1.0);
        }
        // Keep the frame right-handed in (u, v, n) order.
        let (u, v, p1, p2) = if dot(cross(u, v), n) < 0.0 {
            (v, u, [dot(t2, v), dot(t2, u)], [len(t1), 0.0])
        } else {
            (u, v, [len(t1), 0.0], [dot(t2, u), dot(t2, v)])
        };
        Shape::Extrusion {
            frame: Frame { origin: a, u, v, n },
            outer: vec![[0.0, 0.0], p1, p2],
            holes: vec![],
            depth: self.length(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ZoneKind {
    /// Nothing but the host parts may enter (shackle swing, hook throat,
    /// sling path, weld torch access).
    KeepOut,
    /// A path that must stay open (a pin through a bore).
    Clear,
    /// Where something must sit (a lug must lie inside this).
    KeepIn,
}

/// A boundary that is not a part: design intent written as a field.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Zone {
    pub mark: String,
    pub name: String,
    pub kind: ZoneKind,
    pub shape: Shape,
    /// Parts allowed inside a keep-out (the lug a shackle hangs from).
    #[serde(default)]
    pub hosts: Vec<String>,
}

impl Assembly {
    /// The rules every stored assembly keeps: units we know, unique marks,
    /// finite numbers and fields that make sense.
    pub fn check(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("The assembly needs a name".into());
        }
        if self.units != "in" && self.units != "mm" {
            return Err("Units must be \"in\" or \"mm\"".into());
        }
        if self.parts.is_empty() {
            return Err("An assembly needs at least one part".into());
        }
        if self.parts.len() + self.beads.len() + self.zones.len() > 5000 {
            return Err("That assembly is too big (5000 parts, beads and zones at most)".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        let marks = self
            .parts
            .iter()
            .map(|p| &p.mark)
            .chain(self.beads.iter().map(|b| &b.mark))
            .chain(self.zones.iter().map(|z| &z.mark));
        for m in marks {
            if m.trim().is_empty() {
                return Err("Every part, bead and zone needs a mark".into());
            }
            if m.contains('|') || m.contains('/') {
                return Err(format!("Mark {m} may not contain | or /"));
            }
            if !seen.insert(m.as_str()) {
                return Err(format!("Mark {m} is used twice"));
            }
        }
        for p in &self.parts {
            p.shape.check().map_err(|e| format!("{}: {e}", p.mark))?;
        }
        for b in &self.beads {
            let fin = b
                .root
                .iter()
                .chain(&b.toes)
                .all(|q| q.iter().all(|x| x.is_finite()));
            if !fin || !(b.leg > 0.0) || b.length() <= 0.0 {
                return Err(format!(
                    "{}: a bead needs a root line and a positive leg",
                    b.mark
                ));
            }
        }
        for z in &self.zones {
            z.shape.check().map_err(|e| format!("{}: {e}", z.mark))?;
            for h in &z.hosts {
                if self.part(h).is_none() {
                    return Err(format!("{}: host {h} is not a part", z.mark));
                }
            }
        }
        Ok(())
    }

    pub fn part(&self, mark: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.mark == mark)
    }

    pub fn bounds(&self) -> Aabb {
        self.parts
            .iter()
            .map(|p| p.shape.bounds())
            .chain(self.beads.iter().map(|b| b.shape().bounds()))
            .fold(Aabb::EMPTY, Aabb::union)
    }

    /// Distance to the nearest solid (parts and beads), and which one.
    /// Index `< parts.len()` is a part, otherwise a bead.
    pub fn nearest(&self, p: V3) -> (f64, usize) {
        let mut best = (f64::INFINITY, usize::MAX);
        for (i, part) in self.parts.iter().enumerate() {
            let d = part.shape.dist(p);
            if d < best.0 {
                best = (d, i);
            }
        }
        for (i, b) in self.beads.iter().enumerate() {
            let d = b.shape().dist(p);
            if d < best.0 {
                best = (d, self.parts.len() + i);
            }
        }
        best
    }
}
