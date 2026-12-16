//! The thing's own fields. Anything that names another node is an edge.

use std::collections::BTreeMap;

use ses_system::{Body, KindRef, Level, Thing};
use ses_units::Length;

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
pub(crate) struct ThingRec {
    #[n(0)]
    kind: String,
    #[n(1)]
    level: String,
    #[n(2)]
    name: String,
    /// The box round the body, in quanta.
    #[n(3)]
    x: i64,
    #[n(4)]
    y: i64,
    #[n(5)]
    z: i64,
    #[n(6)]
    props: Vec<Prop>,
    /// Empty when the thing plays no role.
    #[n(7)]
    plays: String,
    /// What fills the box when it is not a plain box. Absent for a box, so
    /// a box saved before bodies had shapes reads back unchanged.
    #[n(8)]
    shape: Option<ShapeRec>,
}

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct ShapeRec {
    /// 1 a named section, 2 a prism.
    #[n(0)]
    what: u8,
    /// A section's name.
    #[n(1)]
    name: String,
    /// A section's axis (0 x, 1 y, 2 z).
    #[n(2)]
    along: u8,
    /// A prism's corners, x then y, in quanta.
    #[n(3)]
    outline: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
struct Prop {
    #[n(0)]
    key: String,
    #[n(1)]
    value: String,
}

impl ThingRec {
    pub(crate) fn from_thing(thing: &Thing) -> Self {
        let [x, y, z] = thing.body.sizes();
        Self {
            kind: thing.kind.as_str().to_string(),
            level: thing.level.name().to_string(),
            name: thing.name.clone(),
            x: x.quanta(),
            y: y.quanta(),
            z: z.quanta(),
            props: thing
                .props
                .iter()
                .map(|(key, value)| Prop {
                    key: key.clone(),
                    value: value.clone(),
                })
                .collect(),
            plays: thing.plays.clone().unwrap_or_default(),
            shape: match &thing.body {
                Body::Box { .. } => None,
                Body::Section { shape, along, .. } => Some(ShapeRec {
                    what: 1,
                    name: shape.clone(),
                    along: *along,
                    outline: Vec::new(),
                }),
                Body::Prism { outline, .. } => Some(ShapeRec {
                    what: 2,
                    name: String::new(),
                    along: 2,
                    outline: outline
                        .iter()
                        .flat_map(|[a, b]| [a.quanta(), b.quanta()])
                        .collect(),
                }),
            },
        }
    }

    pub(crate) fn into_thing(self, id: ses_system::ThingId) -> Result<Thing, String> {
        let level =
            Level::from_name(&self.level).ok_or_else(|| format!("{} has an unknown level", id))?;
        let mut props = BTreeMap::new();
        for prop in self.props {
            if props.insert(prop.key.clone(), prop.value).is_some() {
                return Err(format!("{id} repeats a property"));
            }
        }
        let mut thing = Thing::new(id.clone(), KindRef::new(self.kind), level);
        thing.name = self.name;
        let [x, y, z] = [self.x, self.y, self.z].map(Length::from_quanta);
        thing.body = match self.shape {
            None => Body::new_box(x, y, z),
            Some(ShapeRec {
                what: 1,
                name,
                along,
                ..
            }) => {
                let s = [x, y, z];
                let (w, d) = match along {
                    0 => (s[1], s[2]),
                    1 => (s[0], s[2]),
                    _ => (s[0], s[1]),
                };
                Body::Section {
                    shape: name,
                    w,
                    d,
                    length: s[along.min(2) as usize],
                    along,
                }
            }
            Some(ShapeRec {
                what: 2, outline, ..
            }) => Body::Prism {
                outline: outline
                    .chunks(2)
                    .map(|c| {
                        [
                            Length::from_quanta(c[0]),
                            Length::from_quanta(*c.get(1).unwrap_or(&0)),
                        ]
                    })
                    .collect(),
                depth: z,
            },
            Some(_) => return Err(format!("{id} has a body this version cannot read")),
        };
        thing.props = props;
        thing.plays = if self.plays.is_empty() {
            None
        } else {
            Some(self.plays)
        };
        Ok(thing)
    }
}

/// The head of a project system. Its graph version is the revision; the
/// count is kept so the payload is never empty.
#[derive(Debug, Clone, PartialEq, Eq, minicbor::Encode, minicbor::Decode)]
pub(crate) struct HeadRec {
    #[n(0)]
    pub(crate) saves: u64,
}
