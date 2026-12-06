//! Templates: the company library of relational subtrees (ADR 0018).
//!
//! A template is what an assembly calls out ("F1: 11 7/8\" TJI @ 16\"").
//! It holds nodes and relationships written against stand-in names, never
//! positions:
//!
//! * `$asm`: the assembly it is applied to (the floor, roof);
//! * `$on`: what that assembly sits on (its first support);
//! * `$eave_a`, `$eave_b`, `$end_a`, `$end_b`: a roof's eave walls and end
//!   walls (south and north, west and east for a ridge running east-west);
//! * `$wall`, `$beam`: an attached roof's wall and the beam holding its
//!   free edge.
//!
//! Applying a template swaps the stand-ins for the assembly's own parts,
//! so the same subtree frames any floor or roof it is applied to.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_criteria::geometry::{Axis, Side};
use ses_criteria::parts::{Link as PartLink, PartKind, Structure};

use super::rickert::{BeamLine, frame_floor, frame_gable, frame_porch};
use super::{Face, Link, Node, Source, Tree};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppliesTo {
    #[default]
    Floor,
    /// A roof on walls.
    Roof,
    /// A roof attached to a wall and held by a beam (a porch).
    AttachedRoof,
}

impl AppliesTo {
    pub const ALL: [AppliesTo; 3] = [AppliesTo::Floor, AppliesTo::Roof, AppliesTo::AttachedRoof];
    pub fn label(self) -> &'static str {
        match self {
            AppliesTo::Floor => "Floor",
            AppliesTo::Roof => "Roof on walls",
            AppliesTo::AttachedRoof => "Porch roof",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Template {
    /// Short key the office calls it by ("floor-tji-16").
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub applies_to: AppliesTo,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Numbers set on the assembly (`joist_d`, `sheathing_t`), inches.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub numbers: BTreeMap<String, String>,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
}

/// The stand-ins a template may name.
pub const STAND_INS: [&str; 8] = [
    "$asm", "$on", "$eave_a", "$eave_b", "$end_a", "$end_b", "$wall", "$beam",
];

impl Template {
    pub fn check(&self) -> Result<(), String> {
        if self.key.trim().is_empty() {
            return Err("A template needs a key".into());
        }
        if self.name.trim().is_empty() {
            return Err("A template needs a name".into());
        }
        let ids: Vec<&str> = self.nodes.iter().map(|n| n.id.as_str()).collect();
        for l in &self.links {
            if !ids.contains(&l.node.as_str()) {
                return Err(format!(
                    "A relationship places {}, which is not in the template",
                    l.node
                ));
            }
            for f in l.rel.faces() {
                if !ids.contains(&f.node.as_str()) && !STAND_INS.contains(&f.node.as_str()) {
                    return Err(format!(
                        "A relationship names {}, which is neither in the template nor a stand-in",
                        f.node
                    ));
                }
            }
        }
        Ok(())
    }

    /// The stand-ins for assembly `target` of `s`.
    pub fn stand_ins(
        &self,
        s: &Structure,
        target: &str,
    ) -> Result<BTreeMap<&'static str, String>, String> {
        let part = s
            .part(target)
            .ok_or_else(|| format!("{target} is not an assembly of this building"))?;
        let mut m = BTreeMap::new();
        m.insert("$asm", target.to_string());
        let lower: Vec<String> = s
            .links
            .iter()
            .find_map(|l| match l {
                PartLink::On { upper, lower } if upper == target => Some(lower.clone()),
                _ => None,
            })
            .unwrap_or_default();
        if let Some(first) = lower.first() {
            m.insert("$on", first.clone());
        }
        match (&part.kind, self.applies_to) {
            (PartKind::Floor { .. }, AppliesTo::Floor) => {}
            (PartKind::Roof { ridge, .. }, AppliesTo::Roof) => {
                let wall = |side: Side| {
                    lower.iter().find(|w| matches!(s.part(w).map(|p| &p.kind), Some(PartKind::Wall { side: x, .. }) if *x == side)).cloned()
                };
                let (ea, eb, na, nb) = match ridge {
                    Axis::X => (Side::South, Side::North, Side::West, Side::East),
                    Axis::Y => (Side::West, Side::East, Side::South, Side::North),
                };
                for (k, side) in [
                    ("$eave_a", ea),
                    ("$eave_b", eb),
                    ("$end_a", na),
                    ("$end_b", nb),
                ] {
                    m.insert(
                        k,
                        wall(side).ok_or_else(|| {
                            format!("{} has no {} wall under it", part.name, side.label())
                        })?,
                    );
                }
            }
            (PartKind::Roof { .. }, AppliesTo::AttachedRoof) => {
                let wall = s.links.iter().find_map(|l| match l {
                    PartLink::Attached { part, host, .. } if part == target => Some(host.clone()),
                    _ => None,
                });
                let beam = s.links.iter().find_map(|l| match l {
                    PartLink::Held { part, support } if part == target => Some(support.clone()),
                    _ => None,
                });
                m.insert(
                    "$wall",
                    wall.ok_or_else(|| format!("{} is not attached to a wall", part.name))?,
                );
                m.insert(
                    "$beam",
                    beam.ok_or_else(|| format!("{} is not held by a beam", part.name))?,
                );
            }
            _ => {
                return Err(format!(
                    "{} is for a {}; {} is a {}",
                    self.name,
                    self.applies_to.label().to_lowercase(),
                    part.name,
                    part.kind.label().to_lowercase()
                ));
            }
        }
        Ok(m)
    }

    /// Hang this template's subtree under assembly `target`. What the
    /// template made there before (nodes from any template on `target`) is
    /// replaced. Returns the new node ids.
    pub fn apply(
        &self,
        tree: &mut Tree,
        s: &Structure,
        target: &str,
        source: Source,
        from: &str,
    ) -> Result<Vec<String>, String> {
        self.check()?;
        let map = self.stand_ins(s, target)?;
        let old: Vec<String> = tree.children(target).iter().map(|n| n.id.clone()).collect();
        for id in old {
            tree.remove(&id);
        }
        let rename = |id: &str| -> String {
            for (k, v) in &map {
                if id == *k {
                    return v.clone();
                }
                if let Some(rest) = id.strip_prefix(&format!("{k}.")) {
                    return format!("{v}.{rest}");
                }
            }
            id.to_string()
        };
        let mut ids = Vec::new();
        for n in &self.nodes {
            let mut n = n.clone();
            n.id = rename(&n.id);
            n.parent = rename(&n.parent);
            if tree.node(&n.id).is_some() || s.part(&n.id).is_some() {
                return Err(format!("{} is already used", n.id));
            }
            ids.push(n.id.clone());
            tree.nodes.push(n);
        }
        for l in &self.links {
            let mut l = l.clone();
            l.node = rename(&l.node);
            for f in l.rel.faces_mut() {
                f.node = rename(&f.node);
            }
            l.props.source = source;
            tree.links.push(l);
        }
        let nums = tree.assembly.entry(target.to_string()).or_default();
        for (k, v) in &self.numbers {
            nums.insert(k.clone(), v.clone());
        }
        if !from.is_empty() {
            nums.insert("template".into(), from.to_string());
        }
        Ok(ids)
    }
}

/// Write a template with the same functions that frame Rickert, against
/// the stand-ins.
fn template(
    key: &str,
    name: &str,
    applies_to: AppliesTo,
    note: &str,
    numbers: &[(&str, &str)],
    build: impl FnOnce(&mut Tree, &Structure),
) -> Template {
    let mut t = Tree::default();
    build(&mut t, &Structure::default());
    for l in &mut t.links {
        l.props.source = Source::Template;
    }
    Template {
        key: key.into(),
        name: name.into(),
        applies_to,
        note: note.into(),
        numbers: numbers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        nodes: t.nodes,
        links: t.links,
    }
}

/// The templates that ship with SES.
pub fn builtins() -> Vec<Template> {
    vec![
        template(
            "floor-tji-1178-16",
            "Floor: 11 7/8\" TJI @ 16\" o.c.",
            AppliesTo::Floor,
            "Rims on all edges, joists between the west and east rims, 3/4\" sheathing. Add beams and openings in the node editor.",
            &[("joist_d", "11.875"), ("sheathing_t", "0.75")],
            |t, s| {
                frame_floor(
                    t,
                    s,
                    "$asm",
                    &[("$on", Face::Top)],
                    "11 7/8\" TJI 210",
                    "16",
                    &[],
                    None,
                );
            },
        ),
        template(
            "floor-tji-1178-16-stair",
            "Floor: 11 7/8\" TJI @ 16\" o.c., flush beams at a stair",
            AppliesTo::Floor,
            "Two flush LVL beams 3'-11 1/2\" apart with the stair between them (the Rickert floors).",
            &[("joist_d", "11.875"), ("sheathing_t", "0.75")],
            |t, s| {
                frame_floor(
                    t,
                    s,
                    "$asm",
                    &[("$on", Face::Top)],
                    "11 7/8\" TJI 210",
                    "16",
                    &[
                        BeamLine {
                            mark: "B2-1",
                            offset: "17*12 + 1.25",
                        },
                        BeamLine {
                            mark: "B2-1",
                            offset: "3*12 + 11.5",
                        },
                    ],
                    Some(("Stair", "6*12 + 2", "11*12")),
                );
            },
        ),
        template(
            "floor-2x10-16",
            "Floor: 2x10 DF #2 @ 16\" o.c.",
            AppliesTo::Floor,
            "Sawn joists; nominal 2x10 is 1 1/2\" x 9 1/4\".",
            &[("joist_d", "9.25"), ("sheathing_t", "0.75")],
            |t, s| {
                frame_floor(
                    t,
                    s,
                    "$asm",
                    &[("$on", Face::Top)],
                    "2x10 DF #2",
                    "16",
                    &[],
                    None,
                );
                for n in &mut t.nodes {
                    if n.kind == super::Kind::Joist {
                        n.b = "1.5".into();
                    }
                }
            },
        ),
        template(
            "roof-scissor-24",
            "Roof: engineered scissor trusses @ 24\" o.c.",
            AppliesTo::Roof,
            "Trusses between the eave walls with 12\" overhangs, a gable end truss on each end wall (detail H/SD1).",
            &[],
            |t, _| {
                frame_gable(
                    t,
                    "$asm",
                    "$eave_a",
                    "$eave_b",
                    "$end_a",
                    "$end_b",
                    "Engineered scissor truss",
                    "24",
                    "12",
                    "4",
                );
            },
        ),
        template(
            "roof-common-24",
            "Roof: common trusses @ 24\" o.c.",
            AppliesTo::Roof,
            "Flat bottom chord, 12\" overhangs.",
            &[],
            |t, _| {
                frame_gable(
                    t,
                    "$asm",
                    "$eave_a",
                    "$eave_b",
                    "$end_a",
                    "$end_b",
                    "Engineered common truss",
                    "24",
                    "12",
                    "0",
                );
            },
        ),
        template(
            "porch-rafters-2x8-24",
            "Porch: 2x8 rafters @ 24\" o.c.",
            AppliesTo::AttachedRoof,
            "From the wall to the beam, 18\" past the beam.",
            &[],
            |t, _| {
                frame_porch(
                    t,
                    "$asm",
                    "$wall",
                    "$beam",
                    "2x8 DF #2 rafters",
                    "24",
                    "18",
                    (Face::West, Face::East),
                );
            },
        ),
    ]
}

pub fn builtin(key: &str) -> Option<Template> {
    builtins().into_iter().find(|t| t.key == key)
}

/// Frame every floor and roof of a building with the default templates:
/// the quickest way from the criteria's building to framing plans.
pub fn frame_building(s: &Structure) -> (Tree, Vec<String>) {
    let mut tree = Tree::default();
    let mut notes = Vec::new();
    for f in &s.parts {
        if matches!(f.kind, PartKind::Foundation { .. }) {
            tree.assembly
                .entry(f.id.clone())
                .or_default()
                .insert("t".into(), "8".into());
        }
    }
    for p in &s.parts {
        let key = match &p.kind {
            PartKind::Floor { .. } => "floor-tji-1178-16",
            PartKind::Roof { .. } if s.attached_side(&p.id).is_some() => "porch-rafters-2x8-24",
            PartKind::Roof { .. } => "roof-scissor-24",
            _ => continue,
        };
        let t = builtin(key).expect("built-in");
        if let Err(e) = t.apply(
            &mut tree,
            s,
            &p.id,
            Source::Template,
            &format!("builtin:{key}"),
        ) {
            notes.push(format!("{}: {e}", p.name));
        }
    }
    (tree, notes)
}

impl Template {
    /// The framing under assembly `asm` as a template: its nodes and
    /// relationships with the assembly and its supports written as
    /// stand-ins, so it can frame another floor or roof.
    pub fn from_assembly(
        tree: &Tree,
        s: &Structure,
        asm: &str,
        key: &str,
        name: &str,
    ) -> Result<Template, String> {
        let part = s
            .part(asm)
            .ok_or_else(|| format!("{asm} is not an assembly"))?;
        let applies_to = match &part.kind {
            PartKind::Floor { .. } => AppliesTo::Floor,
            PartKind::Roof { .. } if s.attached_side(asm).is_some() => AppliesTo::AttachedRoof,
            PartKind::Roof { .. } => AppliesTo::Roof,
            _ => {
                return Err(format!(
                    "Only floors and roofs make templates yet ({} is a {})",
                    part.name,
                    part.kind.label().to_lowercase()
                ));
            }
        };
        let mut t = Template {
            key: key.into(),
            name: name.into(),
            applies_to,
            ..Default::default()
        };
        // Stand-ins, most specific first: the assembly, then its supports.
        let map = t.stand_ins(s, asm)?;
        let mut back: Vec<(String, &str)> = map.iter().map(|(k, v)| (v.clone(), *k)).collect();
        back.sort_by_key(|(_, k)| if *k == "$asm" { 0 } else { 1 });
        let rename = |id: &str| -> String {
            for (v, k) in &back {
                if id == v {
                    return k.to_string();
                }
                if let Some(rest) = id.strip_prefix(&format!("{v}.")) {
                    return format!("{k}.{rest}");
                }
            }
            id.to_string()
        };
        let mut ids = Vec::new();
        let mut stack = vec![asm.to_string()];
        while let Some(p) = stack.pop() {
            for n in tree.children(&p) {
                ids.push(n.id.clone());
                stack.push(n.id.clone());
            }
        }
        for n in tree.nodes.iter().filter(|n| ids.contains(&n.id)) {
            let mut n = n.clone();
            n.id = rename(&n.id);
            n.parent = rename(&n.parent);
            t.nodes.push(n);
        }
        for l in tree.links.iter().filter(|l| ids.contains(&l.node)) {
            let mut l = l.clone();
            l.node = rename(&l.node);
            for f in l.rel.faces_mut() {
                f.node = rename(&f.node);
            }
            l.props.source = Source::Template;
            t.links.push(l);
        }
        if let Some(nums) = tree.assembly.get(asm) {
            t.numbers = nums
                .iter()
                .filter(|(k, _)| k.as_str() != "template")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
        }
        t.check()?;
        Ok(t)
    }
}
