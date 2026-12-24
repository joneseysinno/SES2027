//! The criteria building as things in the system core (system-core plan,
//! step 5).
//!
//! The building is one thing (kind `building`). Each part is a thing in
//! it, with its kind from the building library (`wall`, `roof`,
//! `support/footing`, `system/post-line` ...). The part's id (`roof-1`,
//! `wall-n`) is its mark; the thing keeps its node for as long as the part
//! keeps its id, so a criteria save no longer makes new nodes.
//!
//! A part's numbers are properties, written with Rust's shortest exact
//! form so they read back bit for bit. Each relationship is a core edge
//! (`rel.bears_on`, `rel.attached`, `rel.supports`, `rel.abuts`) for
//! every other reader, and its numbers and its place in the list are a
//! `link.NNNN` property on the part it places.

use std::collections::BTreeMap;

use ses_system::{Body, Constraint, Level, Meaning, Model, Thing, ThingId};
use ses_units::Length;

use super::{FoundationForm, Link, Overhangs, Part, PartKind, Structure};
use crate::geometry::{Axis, RoofForm, Side};

/// The kind of the thing that is the building.
pub const KIND: &str = "building";

type Props = BTreeMap<String, String>;

const SIDES: [Side; 4] = [Side::North, Side::South, Side::East, Side::West];

fn num(v: f64) -> String {
    format!("{v}")
}

fn set(props: &mut Props, key: impl Into<String>, value: impl Into<String>) {
    props.insert(key.into(), value.into());
}

fn text<'a>(props: &'a Props, key: &str) -> &'a str {
    props.get(key).map(String::as_str).unwrap_or("")
}

fn read(props: &Props, key: &str) -> Result<f64, String> {
    text(props, key)
        .parse()
        .map_err(|_| format!("{key} is not a number"))
}

fn side(name: &str) -> Result<Side, String> {
    SIDES
        .into_iter()
        .find(|s| s.label() == name)
        .ok_or_else(|| format!("\"{name}\" is not a side"))
}

fn roof_name(form: RoofForm) -> String {
    format!("{form:?}").to_lowercase()
}

fn roof_form(name: &str) -> Result<RoofForm, String> {
    RoofForm::ALL
        .into_iter()
        .find(|f| roof_name(*f) == name)
        .ok_or_else(|| format!("\"{name}\" is not a roof form"))
}

/// The library kind of a part.
pub fn kind_of(kind: &PartKind) -> &'static str {
    match kind {
        PartKind::Foundation { .. } => "foundation",
        PartKind::Footing { .. } => "support/footing",
        PartKind::Floor { .. } => "floor",
        PartKind::Wall { .. } => "wall",
        PartKind::Roof { .. } => "roof",
        PartKind::Beam { .. } => "system/beam",
        PartKind::Posts { .. } => "system/post-line",
    }
}

/// A part's rank, as the catalog has it.
fn level_of(kind: &PartKind) -> Level {
    Level::from_name(kind.thing().rank().name()).unwrap_or(Level::Assembly)
}

fn zero_box() -> Body {
    Body::new_box(Length::ZERO, Length::ZERO, Length::ZERO)
}

fn put_kind(props: &mut Props, kind: &PartKind) {
    match kind {
        PartKind::Foundation {
            form,
            length,
            width,
            top_ft,
            at,
        } => {
            set(props, "form", form.id());
            set(props, "length", num(*length));
            set(props, "width", num(*width));
            set(props, "top", num(*top_ft));
            if let Some([x, y]) = at {
                set(props, "at.x", num(*x));
                set(props, "at.y", num(*y));
            }
        }
        PartKind::Footing {
            width_ft,
            thickness_ft,
            bottom_ft,
        } => {
            set(props, "width", num(*width_ft));
            set(props, "thickness", num(*thickness_ft));
            set(props, "bottom", num(*bottom_ft));
        }
        PartKind::Floor { thickness_ft } => set(props, "thickness", num(*thickness_ft)),
        PartKind::Wall {
            side,
            height_ft,
            parapet_ft,
        } => {
            set(props, "side", side.label());
            set(props, "height", num(*height_ft));
            set(props, "parapet", num(*parapet_ft));
        }
        PartKind::Roof {
            form,
            pitch,
            ridge,
            reversed,
            heel_ft,
            overhang,
            surface,
            open,
        } => {
            set(props, "form", roof_name(*form));
            set(props, "pitch", num(*pitch));
            set(props, "ridge", if *ridge == Axis::Y { "y" } else { "x" });
            set(props, "reversed", if *reversed { "true" } else { "false" });
            set(props, "heel", num(*heel_ft));
            set(props, "overhang.north", num(overhang.north));
            set(props, "overhang.south", num(overhang.south));
            set(props, "overhang.east", num(overhang.east));
            set(props, "overhang.west", num(overhang.west));
            if let Some(s) = surface {
                set(props, "surface", s.clone());
            }
            if *open {
                set(props, "open", "true");
            }
        }
        PartKind::Beam { depth_ft } => set(props, "depth", num(*depth_ft)),
        PartKind::Posts {
            count,
            bays_ft,
            base_ft,
        } => {
            set(props, "count", count.to_string());
            let bays: Vec<String> = bays_ft.iter().map(|b| num(*b)).collect();
            set(props, "bays", bays.join(","));
            set(props, "base", num(*base_ft));
        }
    }
}

fn read_kind(kind: &str, props: &Props) -> Result<PartKind, String> {
    Ok(match kind {
        "foundation" => PartKind::Foundation {
            form: FoundationForm::ALL
                .into_iter()
                .find(|f| f.id() == text(props, "form"))
                .unwrap_or_default(),
            length: read(props, "length")?,
            width: read(props, "width")?,
            top_ft: read(props, "top")?,
            at: match props.contains_key("at.x") {
                true => Some([read(props, "at.x")?, read(props, "at.y")?]),
                false => None,
            },
        },
        "support/footing" => PartKind::Footing {
            width_ft: read(props, "width")?,
            thickness_ft: read(props, "thickness")?,
            bottom_ft: read(props, "bottom")?,
        },
        "floor" => PartKind::Floor {
            thickness_ft: read(props, "thickness")?,
        },
        "wall" => PartKind::Wall {
            side: side(text(props, "side"))?,
            height_ft: read(props, "height")?,
            parapet_ft: read(props, "parapet")?,
        },
        "roof" => PartKind::Roof {
            form: roof_form(text(props, "form"))?,
            pitch: read(props, "pitch")?,
            ridge: if text(props, "ridge") == "y" {
                Axis::Y
            } else {
                Axis::X
            },
            reversed: text(props, "reversed") == "true",
            heel_ft: read(props, "heel")?,
            overhang: Overhangs {
                north: read(props, "overhang.north")?,
                south: read(props, "overhang.south")?,
                east: read(props, "overhang.east")?,
                west: read(props, "overhang.west")?,
            },
            surface: props.get("surface").cloned(),
            open: text(props, "open") == "true",
        },
        "system/beam" => PartKind::Beam {
            depth_ft: read(props, "depth")?,
        },
        "system/post-line" => PartKind::Posts {
            count: text(props, "count")
                .parse()
                .map_err(|_| "count is not a number".to_string())?,
            bays_ft: match text(props, "bays") {
                "" => Vec::new(),
                list => list
                    .split(',')
                    .map(|b| b.parse().map_err(|_| "a bay is not a number".to_string()))
                    .collect::<Result<_, _>>()?,
            },
            base_ft: read(props, "base")?,
        },
        other => return Err(format!("\"{other}\" is not a building part")),
    })
}

/// Turn `structure` into things: the building `root` (held by `parent`)
/// and one thing per part. `keep` maps a part id to the id its thing
/// already has; any other part gets `new:<id>`.
pub fn to_things(
    structure: &Structure,
    root: &ThingId,
    parent: Option<&ThingId>,
    keep: &BTreeMap<String, ThingId>,
) -> Vec<Thing> {
    let id = |mark: &str| {
        keep.get(mark)
            .cloned()
            .unwrap_or_else(|| ThingId::new(format!("new:{mark}")))
    };
    let mut top = Thing::new(root.clone(), KIND, Level::System);
    top.name = "Building".into();
    top.parent = parent.cloned();
    top.body = zero_box();
    let mut out = vec![top];
    let mut at: BTreeMap<&str, usize> = BTreeMap::new();
    for (k, p) in structure.parts.iter().enumerate() {
        let mut t = Thing::new(id(&p.id), kind_of(&p.kind), level_of(&p.kind));
        t.name = p.name.clone();
        t.parent = Some(root.clone());
        t.body = zero_box();
        set(&mut t.props, "mark", p.id.clone());
        set(&mut t.props, "order", format!("{k:04}"));
        put_kind(&mut t.props, &p.kind);
        at.insert(p.id.as_str(), out.len());
        out.push(t);
    }
    let rel = |meaning: Meaning, to: &str| Constraint {
        meaning,
        own_face: String::new(),
        to: id(to),
        face: String::new(),
        offset: Length::ZERO,
        locked: false,
        said: Default::default(),
    };
    for (i, link) in structure.links.iter().enumerate() {
        let (owner, said, core): (&str, String, Vec<(&str, Constraint)>) = match link {
            Link::On { upper, lower } => (
                upper,
                format!("on|{}", lower.join(",")),
                lower
                    .iter()
                    .map(|l| (upper.as_str(), rel(Meaning::BearsOn, l)))
                    .collect(),
            ),
            Link::Attached {
                part,
                host,
                below_eave_ft,
                depth_ft,
                from_ft,
                width_ft,
            } => (
                part,
                format!(
                    "attached|{host}|{}|{}|{}|{}",
                    num(*below_eave_ft),
                    num(*depth_ft),
                    num(*from_ft),
                    num(*width_ft)
                ),
                vec![(part.as_str(), rel(Meaning::Attached, host))],
            ),
            // The support supports the part: the core edge runs that way.
            Link::Held { part, support } => (
                part,
                format!("held|{support}"),
                vec![(support.as_str(), rel(Meaning::Supports, part))],
            ),
            Link::Beside {
                part,
                host,
                side,
                offset_ft,
            } => (
                part,
                format!("beside|{host}|{}|{}", side.label(), num(*offset_ft)),
                vec![(part.as_str(), rel(Meaning::Abuts, host))],
            ),
        };
        // A link to a part that is not there is left out, as before.
        let ends: Vec<&str> = match link {
            Link::On { upper, lower } => std::iter::once(upper.as_str())
                .chain(lower.iter().map(String::as_str))
                .collect(),
            Link::Attached { part, host, .. } | Link::Beside { part, host, .. } => {
                vec![part, host]
            }
            Link::Held { part, support } => vec![part, support],
        };
        if !ends.iter().all(|e| at.contains_key(e)) {
            continue;
        }
        let k = at[owner];
        set(&mut out[k].props, format!("link.{i:04}"), said);
        for (from, c) in core {
            let t = &mut out[at[from]];
            if !t.rels.contains(&c) {
                t.rels.push(c);
            }
        }
    }
    out
}

/// Read the building whose thing is `root` back from `model`. Framing
/// systems are not things; the caller adds them.
pub fn from_things(root: &ThingId, model: &Model) -> Result<Structure, String> {
    model
        .get(root)
        .filter(|t| t.kind.as_str() == KIND)
        .ok_or_else(|| "that is not a building".to_string())?;
    let mut parts: Vec<(&str, Part)> = Vec::new();
    let mut links: Vec<(String, Link)> = Vec::new();
    for t in model
        .things
        .iter()
        .filter(|t| t.parent.as_ref() == Some(root) && t.props.contains_key("mark"))
    {
        let mark = text(&t.props, "mark").to_string();
        parts.push((
            text(&t.props, "order"),
            Part {
                id: mark.clone(),
                name: t.name.clone(),
                kind: read_kind(t.kind.as_str(), &t.props)?,
            },
        ));
        for (key, said) in t.props.range("link.".to_string()..) {
            let Some(order) = key.strip_prefix("link.") else {
                break;
            };
            let f: Vec<&str> = said.split('|').collect();
            let n = |i: usize| -> Result<f64, String> {
                f.get(i)
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("{mark} has a relationship it cannot read"))
            };
            let s = |i: usize| f.get(i).map(|v| v.to_string()).unwrap_or_default();
            let link = match f[0] {
                "on" => Link::On {
                    upper: mark.clone(),
                    lower: match f.get(1) {
                        Some(l) if !l.is_empty() => l.split(',').map(str::to_string).collect(),
                        _ => Vec::new(),
                    },
                },
                "attached" => Link::Attached {
                    part: mark.clone(),
                    host: s(1),
                    below_eave_ft: n(2)?,
                    depth_ft: n(3)?,
                    from_ft: n(4)?,
                    width_ft: n(5)?,
                },
                "held" => Link::Held {
                    part: mark.clone(),
                    support: s(1),
                },
                "beside" => Link::Beside {
                    part: mark.clone(),
                    host: s(1),
                    side: side(&s(2))?,
                    offset_ft: n(3)?,
                },
                other => return Err(format!("\"{other}\" is not a relationship")),
            };
            links.push((order.to_string(), link));
        }
    }
    parts.sort_by(|a, b| a.0.cmp(b.0));
    links.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Structure {
        parts: parts.into_iter().map(|(_, p)| p).collect(),
        links: links.into_iter().map(|(_, l)| l).collect(),
        systems: Vec::new(),
    })
}

/// The part ids of the building `root`, with their thing ids.
pub fn marks(root: &ThingId, model: &Model) -> BTreeMap<String, ThingId> {
    model
        .things
        .iter()
        .filter(|t| t.parent.as_ref() == Some(root))
        .filter_map(|t| t.props.get("mark").map(|m| (m.clone(), t.id.clone())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rickert_comes_back_from_its_things_bit_for_bit() {
        let mut s = super::super::starters::rickert();
        s.systems.clear();
        let root = ThingId::new("B");
        let model = Model {
            things: to_things(&s, &root, None, &BTreeMap::new()),
        };
        assert!(model.containment().is_empty());
        assert_eq!(from_things(&root, &model).unwrap(), s);
        // Relationships are core edges too.
        let bears = model
            .things
            .iter()
            .flat_map(|t| &t.rels)
            .filter(|c| c.meaning == Meaning::BearsOn)
            .count();
        assert!(bears > 0);
        // A second pass with the ids kept is the same things.
        let keep = marks(&root, &model);
        assert_eq!(keep.len(), s.parts.len());
        let again = to_things(&s, &root, None, &keep);
        let ids: Vec<_> = again.iter().map(|t| t.id.clone()).collect();
        assert!(ids.iter().skip(1).all(|id| keep.values().any(|k| k == id)));
    }
}
