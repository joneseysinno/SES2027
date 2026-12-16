//! A design as things in the system core (system-core plan, step 4).
//!
//! The design is one thing (kind [`KIND`], rank system). Each group and
//! each part is a thing inside it: a part's parent is its group, a group's
//! parent is the group it is in, and anything in no group sits directly
//! in the design. `P1` and `E1` are marks (the `mark` property); the
//! thing's id is its node, kept for life.
//!
//! What the window typed stays as typed. Sizes, places and offsets are
//! boundary functions ("W / 2", "3'-6\""), so their text is kept in
//! properties and the core gets the numbers they work out to: the box
//! size, the `rel.mates` place, the relationship offsets. The text is the
//! record the window edits; the numbers are what every other reader
//! (the node editor, checks) sees. Saving writes both together.
//!
//! | property | holds |
//! |---|---|
//! | `mark` | `P1`, `E1` |
//! | `order` | position in the window's list |
//! | `role`, `material`, `kind` | the free text the window shows |
//! | `body`, `body.*` | block, rod, profile or section and its sizes as typed |
//! | `hole.N.*` | a hole's place and size as typed |
//! | `repeat.*` | a pattern: count, spacing, axis, split-out copies |
//! | `place.at0`, `place.at1`, `place.gap`, `place.source` | the place as typed |
//! | `units`, `value.N.*` | on the design: what a bare number means, named values |
//!
//! A relationship after the place is its own `rel.*` edge. What the window
//! typed for it (`kind`, `offset` as typed, `source`, `order` in the list)
//! rides on that edge as [`Constraint::said`], not as numbered properties.
//! Designs saved before that keep `rel.N` properties; they are read once
//! and dropped on the next save.

use std::collections::BTreeMap;

use ses_system::{Body as CoreBody, Constraint, Level, Model, Place as CorePlace, Thing, ThingId};
use ses_units::System;

use super::{
    Axis, Body, Design, Face, Group, GroupLevel, Hole, Part, Place, RelKind, Relate, Repeat,
    Source, Value,
};

/// The kind of the thing that is a design.
pub const KIND: &str = "design";

type Props = BTreeMap<String, String>;

fn put(props: &mut Props, key: impl Into<String>, value: &str) {
    if !value.is_empty() {
        props.insert(key.into(), value.to_string());
    }
}

fn always(props: &mut Props, key: impl Into<String>, value: &str) {
    props.insert(key.into(), value.to_string());
}

fn get<'a>(props: &'a Props, key: &str) -> &'a str {
    props.get(key).map(String::as_str).unwrap_or("")
}

fn source_name(s: Source) -> &'static str {
    match s {
        Source::Drawn => "drawn",
        Source::Typed => "typed",
        Source::Ai => "ai",
    }
}

fn source_of(s: &str) -> Source {
    match s {
        "typed" => Source::Typed,
        "ai" => Source::Ai,
        _ => Source::Drawn,
    }
}

fn level_of(level: GroupLevel) -> Level {
    match level {
        GroupLevel::Element => Level::Element,
        GroupLevel::Assembly => Level::Assembly,
        GroupLevel::System => Level::System,
    }
}

fn n(i: usize) -> String {
    format!("{i:03}")
}

/// Turn `design` into things. `root` is the design's own id; `keep` maps
/// a mark to the id its thing already has (so its node is kept); a mark
/// not in `keep` gets the id `new:<mark>`, which the store allocates.
/// `parent` is what holds the design (the project's root).
pub fn to_things(
    design: &Design,
    root: &ThingId,
    parent: Option<&ThingId>,
    keep: &BTreeMap<String, ThingId>,
) -> Vec<Thing> {
    let measure = design.measure();
    let id = |mark: &str| {
        keep.get(mark)
            .cloned()
            .unwrap_or_else(|| ThingId::new(format!("new:{mark}")))
    };
    let mut out = Vec::new();

    let mut top = Thing::new(root.clone(), KIND, Level::System);
    top.name = design.name.clone();
    top.parent = parent.cloned();
    top.body = CoreBody::new_box(
        ses_units::Length::ZERO,
        ses_units::Length::ZERO,
        ses_units::Length::ZERO,
    );
    always(
        &mut top.props,
        "units",
        match design.units {
            System::Metric => "metric",
            _ => "imperial",
        },
    );
    for (i, v) in design.values.iter().enumerate() {
        always(&mut top.props, format!("value.{}.name", n(i)), &v.name);
        always(
            &mut top.props,
            format!("value.{}.formula", n(i)),
            &v.formula,
        );
    }
    out.push(top);

    let holder = |group: &Option<String>| match group {
        Some(g) => id(g),
        None => root.clone(),
    };

    for (k, g) in design.groups.iter().enumerate() {
        let kind = if g.kind.trim().is_empty() {
            g.level.name().to_string()
        } else {
            g.kind.clone()
        };
        let mut t = Thing::new(id(&g.id), kind.as_str(), level_of(g.level));
        t.name = g.name.clone();
        t.parent = Some(holder(&g.parent));
        t.body = CoreBody::new_box(
            ses_units::Length::ZERO,
            ses_units::Length::ZERO,
            ses_units::Length::ZERO,
        );
        always(&mut t.props, "mark", &g.id);
        always(&mut t.props, "order", &format!("{k:05}"));
        put(&mut t.props, "kind", &g.kind);
        put_repeat(&mut t.props, &g.repeat);
        out.push(t);
    }

    for (k, p) in design.parts.iter().enumerate() {
        let kind = if p.role.trim().is_empty() {
            "part".to_string()
        } else {
            p.role.clone()
        };
        let mut t = Thing::new(id(&p.id), kind.as_str(), Level::Part);
        t.name = p.name.clone();
        t.parent = Some(holder(&p.group));
        let [x, y, z] = measure.size(p);
        t.body = CoreBody::new_box(x, y, z);
        let props = &mut t.props;
        always(props, "mark", &p.id);
        always(props, "order", &format!("{k:05}"));
        put(props, "role", &p.role);
        put(props, "material", &p.material);
        put_body(props, &p.body);
        for (i, h) in p.holes.iter().enumerate() {
            always(props, format!("hole.{}.at0", n(i)), &h.at[0]);
            always(props, format!("hole.{}.at1", n(i)), &h.at[1]);
            always(props, format!("hole.{}.d", n(i)), &h.d);
        }
        put_repeat(props, &p.repeat);
        if let Some(pl) = &p.place {
            put(props, "place.at0", &pl.at[0]);
            put(props, "place.at1", &pl.at[1]);
            put(props, "place.gap", &pl.gap);
            always(props, "place.source", source_name(pl.source));
            t.place = Some(CorePlace {
                on: id(&pl.on),
                face: pl.face.name().to_string(),
                at: [measure.length(&pl.at[0]), measure.length(&pl.at[1])],
                gap: measure.length(&pl.gap),
                turn: pl.turn,
                flip: pl.flip,
                locked: pl.locked,
            });
        }
        for (i, r) in p.rels.iter().enumerate() {
            // What the window typed rides on the relationship's own edge
            // (`said.*`), not in numbered properties on the thing.
            let mut said = Props::new();
            always(&mut said, "order", &n(i));
            always(&mut said, "kind", r.kind.name());
            put(&mut said, "offset", &r.offset);
            always(&mut said, "source", source_name(r.source));
            let c = Constraint {
                meaning: r.kind.core(),
                own_face: r.own.name().to_string(),
                to: id(&r.to),
                face: r.face.name().to_string(),
                offset: measure.length(&r.offset),
                locked: r.locked,
                said,
            };
            // The same relationship typed twice is one edge in the core.
            if !t.rels.iter().any(|kept| kept.same_as(&c)) {
                t.rels.push(c);
            }
        }
        out.push(t);
    }
    out
}

fn put_body(props: &mut Props, body: &Body) {
    match body {
        Body::Block { x, y, z } => {
            always(props, "body", "block");
            always(props, "body.x", x);
            always(props, "body.y", y);
            always(props, "body.z", z);
        }
        Body::Rod { d, length } => {
            always(props, "body", "rod");
            always(props, "body.d", d);
            always(props, "body.length", length);
        }
        Body::Profile { outer, depth } => {
            always(props, "body", "profile");
            always(props, "body.depth", depth);
            for (i, [u, v]) in outer.iter().enumerate() {
                always(props, format!("body.outer.{}.u", n(i)), u);
                always(props, format!("body.outer.{}.v", n(i)), v);
            }
        }
        Body::Section {
            shape,
            length,
            along,
        } => {
            always(props, "body", "section");
            always(props, "body.shape", shape);
            always(props, "body.length", length);
            always(props, "body.along", along.name());
        }
    }
}

fn put_repeat(props: &mut Props, repeat: &Option<Repeat>) {
    if let Some(r) = repeat {
        always(props, "repeat.count", &r.count.to_string());
        always(props, "repeat.spacing", &r.spacing);
        always(props, "repeat.along", r.along.name());
        if !r.skip.is_empty() {
            let skip: Vec<String> = r.skip.iter().map(u32::to_string).collect();
            always(props, "repeat.skip", &skip.join(","));
        }
    }
}

/// Numbered entries `<prefix>.NNN...`, in order.
fn said_of<'a>(c: &'a Constraint, key: &str) -> &'a str {
    c.said.get(key).map(String::as_str).unwrap_or("")
}

fn numbered(props: &Props, prefix: &str) -> Vec<String> {
    let mut out: Vec<String> = props
        .keys()
        .filter_map(|k| {
            let rest = k.strip_prefix(prefix)?.strip_prefix('.')?;
            let num = rest.split('.').next()?;
            (num.len() == 3 && num.bytes().all(|b| b.is_ascii_digit())).then(|| num.to_string())
        })
        .collect();
    out.dedup();
    out
}

fn read_body(props: &Props) -> Result<Body, String> {
    Ok(match get(props, "body") {
        "block" => Body::Block {
            x: get(props, "body.x").into(),
            y: get(props, "body.y").into(),
            z: get(props, "body.z").into(),
        },
        "rod" => Body::Rod {
            d: get(props, "body.d").into(),
            length: get(props, "body.length").into(),
        },
        "profile" => Body::Profile {
            outer: numbered(props, "body.outer")
                .iter()
                .map(|i| {
                    [
                        get(props, &format!("body.outer.{i}.u")).to_string(),
                        get(props, &format!("body.outer.{i}.v")).to_string(),
                    ]
                })
                .collect(),
            depth: get(props, "body.depth").into(),
        },
        "section" => Body::Section {
            shape: get(props, "body.shape").into(),
            length: get(props, "body.length").into(),
            along: Axis::from_name(get(props, "body.along")).unwrap_or_default(),
        },
        other => return Err(format!("a part has an unknown body \"{other}\"")),
    })
}

fn read_repeat(props: &Props) -> Result<Option<Repeat>, String> {
    let Some(count) = props.get("repeat.count") else {
        return Ok(None);
    };
    let skip = match get(props, "repeat.skip") {
        "" => Vec::new(),
        list => list
            .split(',')
            .map(|s| {
                s.parse()
                    .map_err(|_| "a split-out copy is not a number".to_string())
            })
            .collect::<Result<_, _>>()?,
    };
    Ok(Some(Repeat {
        count: count
            .parse()
            .map_err(|_| "a repeat count is not a number".to_string())?,
        spacing: get(props, "repeat.spacing").into(),
        along: Axis::from_name(get(props, "repeat.along")).unwrap_or_default(),
        skip,
    }))
}

fn face(name: &str) -> Result<Face, String> {
    Face::from_name(name).ok_or_else(|| format!("\"{name}\" is not a face"))
}

/// Read the design whose thing is `root` back from `model`.
pub fn from_things(root: &ThingId, model: &Model) -> Result<Design, String> {
    let top = model
        .get(root)
        .filter(|t| t.kind.as_str() == KIND)
        .ok_or_else(|| "that is not a design".to_string())?;
    let mark_of: BTreeMap<&ThingId, &str> = model
        .things
        .iter()
        .filter(|t| &t.id != root && model.within(&t.id, root))
        .filter_map(|t| t.props.get("mark").map(|m| (&t.id, m.as_str())))
        .collect();
    let mark = |id: &ThingId| -> Result<String, String> {
        mark_of
            .get(id)
            .map(|m| m.to_string())
            .ok_or_else(|| format!("{id} is not in this design"))
    };
    let up = |t: &Thing| -> Result<Option<String>, String> {
        match &t.parent {
            Some(p) if p == root => Ok(None),
            Some(p) => mark(p).map(Some),
            None => Err(format!("{} is in no design", t.id)),
        }
    };

    let mut groups: Vec<(&str, Group)> = Vec::new();
    let mut parts: Vec<(&str, Part)> = Vec::new();
    for t in model.things.iter().filter(|t| mark_of.contains_key(&t.id)) {
        let props = &t.props;
        let order = get(props, "order");
        if t.level == Level::Part {
            let place = match &t.place {
                None => None,
                Some(pl) => Some(Place {
                    on: mark(&pl.on)?,
                    face: face(&pl.face)?,
                    at: [
                        get(props, "place.at0").into(),
                        get(props, "place.at1").into(),
                    ],
                    gap: get(props, "place.gap").into(),
                    turn: pl.turn,
                    flip: pl.flip,
                    locked: pl.locked,
                    source: source_of(get(props, "place.source")),
                }),
            };
            let mut rels = Vec::new();
            if t.rels.iter().any(|c| c.said.contains_key("kind")) {
                let mut said: Vec<&Constraint> = t.rels.iter().collect();
                said.sort_by(|a, b| said_of(a, "order").cmp(said_of(b, "order")));
                for c in said {
                    let kind = said_of(c, "kind");
                    rels.push(Relate {
                        kind: RelKind::from_name(kind)
                            .ok_or_else(|| format!("\"{kind}\" is not a relationship"))?,
                        own: face(&c.own_face)?,
                        to: mark(&c.to)?,
                        face: face(&c.face)?,
                        offset: said_of(c, "offset").into(),
                        locked: c.locked,
                        source: source_of(said_of(c, "source")),
                    });
                }
            }
            // Saved before relationships carried their own words: numbered
            // `rel.N` properties. Read once; the next save drops them.
            let old = if rels.is_empty() {
                numbered(props, "rel")
            } else {
                Vec::new()
            };
            for i in old {
                let key = format!("rel.{i}");
                let said: Vec<&str> = get(props, &key).split('|').collect();
                let [kind, own, to, other] = said[..] else {
                    return Err(format!("{} has a relationship it cannot read", t.id));
                };
                rels.push(Relate {
                    kind: RelKind::from_name(kind)
                        .ok_or_else(|| format!("\"{kind}\" is not a relationship"))?,
                    own: face(own)?,
                    to: to.to_string(),
                    face: face(other)?,
                    offset: get(props, &format!("{key}.offset")).into(),
                    locked: get(props, &format!("{key}.locked")) == "true",
                    source: source_of(get(props, &format!("{key}.source"))),
                });
            }
            let holes = numbered(props, "hole")
                .iter()
                .map(|i| Hole {
                    at: [
                        get(props, &format!("hole.{i}.at0")).into(),
                        get(props, &format!("hole.{i}.at1")).into(),
                    ],
                    d: get(props, &format!("hole.{i}.d")).into(),
                })
                .collect();
            parts.push((
                order,
                Part {
                    id: get(props, "mark").into(),
                    name: t.name.clone(),
                    role: get(props, "role").into(),
                    material: get(props, "material").into(),
                    group: up(t)?,
                    body: read_body(props)?,
                    holes,
                    place,
                    repeat: read_repeat(props)?,
                    rels,
                },
            ));
        } else {
            let level = match t.level {
                Level::Element => GroupLevel::Element,
                Level::Assembly => GroupLevel::Assembly,
                Level::System => GroupLevel::System,
                Level::Part => unreachable!("parts are read above"),
            };
            groups.push((
                order,
                Group {
                    id: get(props, "mark").into(),
                    name: t.name.clone(),
                    kind: get(props, "kind").into(),
                    level,
                    parent: up(t)?,
                    repeat: read_repeat(props)?,
                },
            ));
        }
    }
    groups.sort_by(|a, b| a.0.cmp(b.0));
    parts.sort_by(|a, b| a.0.cmp(b.0));

    let values = numbered(&top.props, "value")
        .iter()
        .map(|i| Value {
            name: get(&top.props, &format!("value.{i}.name")).into(),
            formula: get(&top.props, &format!("value.{i}.formula")).into(),
        })
        .collect();
    Ok(Design {
        name: top.name.clone(),
        units: if get(&top.props, "units") == "metric" {
            System::Metric
        } else {
            System::Imperial
        },
        values,
        groups: groups.into_iter().map(|(_, g)| g).collect(),
        parts: parts.into_iter().map(|(_, p)| p).collect(),
    })
}

/// The marks of the things in the design `root`, with their ids (pass it
/// back to [`to_things`] so every node is kept).
pub fn marks(root: &ThingId, model: &Model) -> BTreeMap<String, ThingId> {
    model
        .things
        .iter()
        .filter(|t| &t.id != root && model.within(&t.id, root))
        .filter_map(|t| t.props.get("mark").map(|m| (m.clone(), t.id.clone())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rich() -> Design {
        let s = |t: &str| t.to_string();
        Design {
            name: s("Lug test"),
            units: System::Imperial,
            values: vec![
                Value {
                    name: s("t"),
                    formula: s("3/4\""),
                },
                Value {
                    name: s("w"),
                    formula: s("t * 8"),
                },
            ],
            groups: vec![
                Group {
                    id: s("A1"),
                    name: s("Bar"),
                    kind: s(""),
                    level: GroupLevel::Assembly,
                    parent: None,
                    repeat: None,
                },
                Group {
                    id: s("E1"),
                    name: s("Lug"),
                    kind: s("lug"),
                    level: GroupLevel::Element,
                    parent: Some(s("A1")),
                    repeat: Some(Repeat {
                        count: 2,
                        spacing: s("10'"),
                        along: Axis::X,
                        skip: vec![1],
                    }),
                },
            ],
            parts: vec![
                Part {
                    id: s("P1"),
                    name: s("Web"),
                    role: s("web"),
                    material: s("A36"),
                    group: Some(s("A1")),
                    body: Body::Block {
                        x: s("12'"),
                        y: s("t"),
                        z: s("18\""),
                    },
                    holes: vec![Hole {
                        at: [s("6\""), s("9\"")],
                        d: s("3 1/2\""),
                    }],
                    place: None,
                    repeat: None,
                    rels: vec![],
                },
                Part {
                    id: s("P2"),
                    name: s("Cheek"),
                    role: s(""),
                    material: s(""),
                    group: Some(s("E1")),
                    body: Body::Rod {
                        d: s("2\""),
                        length: s("w"),
                    },
                    holes: vec![],
                    place: Some(Place {
                        on: s("P1"),
                        face: Face::Back,
                        at: [s("1'"), s("")],
                        gap: s("1/8\""),
                        turn: 1,
                        flip: true,
                        locked: true,
                        source: Source::Typed,
                    }),
                    repeat: Some(Repeat {
                        count: 3,
                        spacing: s("3\""),
                        along: Axis::Z,
                        skip: vec![],
                    }),
                    rels: vec![
                        Relate {
                            kind: RelKind::UpTo,
                            own: Face::Right,
                            to: s("P3"),
                            face: Face::Left,
                            offset: s("1/2\""),
                            locked: false,
                            source: Source::Ai,
                        },
                        Relate {
                            kind: RelKind::Flush,
                            own: Face::Top,
                            to: s("P1"),
                            face: Face::Top,
                            offset: s(""),
                            locked: true,
                            source: Source::Drawn,
                        },
                    ],
                },
                Part {
                    id: s("P3"),
                    name: s("Stiffener"),
                    role: s(""),
                    material: s(""),
                    group: None,
                    body: Body::Profile {
                        outer: vec![[s("0"), s("0")], [s("4\""), s("")], [s("0"), s("4\"")]],
                        depth: s("1/2\""),
                    },
                    holes: vec![],
                    place: Some(Place {
                        on: s("P1"),
                        face: Face::Front,
                        at: [s("2'"), s("0")],
                        gap: s(""),
                        turn: 0,
                        flip: false,
                        locked: false,
                        source: Source::Drawn,
                    }),
                    repeat: None,
                    rels: vec![],
                },
                Part {
                    id: s("P4"),
                    name: s("Beam"),
                    role: s("beam"),
                    material: s(""),
                    group: None,
                    body: Body::Section {
                        shape: s("W12x26"),
                        length: s("10'"),
                        along: Axis::Y,
                    },
                    holes: vec![],
                    place: Some(Place {
                        on: s("P1"),
                        face: Face::Top,
                        at: [s("0"), s("0")],
                        gap: s(""),
                        turn: 0,
                        flip: false,
                        locked: false,
                        source: Source::Drawn,
                    }),
                    repeat: None,
                    rels: vec![],
                },
            ],
        }
    }

    #[test]
    fn a_design_comes_back_from_its_things_as_typed() {
        let d = rich();
        let root = ThingId::new("D");
        let things = to_things(&d, &root, None, &BTreeMap::new());
        let model = Model { things };
        assert!(model.containment().is_empty(), "{:?}", model.containment());
        assert_eq!(from_things(&root, &model).unwrap(), d);

        // The core sees the numbers: the web is 12' x 3/4" x 18".
        let web = model.get(&ThingId::new("new:P1")).unwrap();
        assert_eq!(
            web.body.sizes(),
            [
                ses_units::Length::feet(12),
                ses_units::Length::inch_fraction(3, 4),
                ses_units::Length::inches(18)
            ]
        );
        let cheek = model.get(&ThingId::new("new:P2")).unwrap();
        assert_eq!(cheek.parent, Some(ThingId::new("new:E1")));
        assert_eq!(
            cheek.place.as_ref().unwrap().gap,
            ses_units::Length::inch_fraction(1, 8)
        );
        assert_eq!(cheek.rels.len(), 2);
        assert_eq!(cheek.rels[0].meaning, ses_system::Meaning::UpTo);

        // The typed words ride on the relationship, not on the thing.
        assert!(cheek.props.keys().all(|k| !k.starts_with("rel.")));
        assert_eq!(said_of(&cheek.rels[0], "order"), "000");
        assert_eq!(said_of(&cheek.rels[0], "source"), "ai");
    }

    #[test]
    fn a_design_saved_with_numbered_relationship_props_still_reads() {
        let d = rich();
        let root = ThingId::new("D");
        let mut things = to_things(&d, &root, None, &BTreeMap::new());
        let cheek = things
            .iter_mut()
            .find(|t| t.id == ThingId::new("new:P2"))
            .unwrap();
        let p2 = d.parts.iter().find(|p| p.id == "P2").unwrap();
        for (i, r) in p2.rels.iter().enumerate() {
            let key = format!("rel.{}", n(i));
            let line = format!("{}|{}|{}|{}", r.kind.name(), r.own.name(), r.to, r.face.name());
            cheek.props.insert(key.clone(), line);
            cheek.props.insert(format!("{key}.offset"), r.offset.clone());
            cheek.props.insert(format!("{key}.source"), source_name(r.source).into());
            if r.locked {
                cheek.props.insert(format!("{key}.locked"), "true".into());
            }
        }
        for c in &mut cheek.rels {
            c.said.clear();
        }
        let model = Model { things };
        assert_eq!(from_things(&root, &model).unwrap(), d);
    }

    #[test]
    fn marks_keep_their_things() {
        let d = rich();
        let root = ThingId::new("D");
        let model = Model {
            things: to_things(&d, &root, None, &BTreeMap::new()),
        };
        let keep = marks(&root, &model);
        assert_eq!(keep.len(), 6);
        let again = to_things(&d, &root, None, &keep);
        assert_eq!(again, model.things);
    }
}
