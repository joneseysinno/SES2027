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
    /// The box, in quanta. The model has one body shape.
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
        let mut thing = Thing::new(id, KindRef::new(self.kind), level);
        thing.name = self.name;
        thing.body = Body::new_box(
            Length::from_quanta(self.x),
            Length::from_quanta(self.y),
            Length::from_quanta(self.z),
        );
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
