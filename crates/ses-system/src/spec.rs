//! Types, roles and view queries.
//!
//! A type is a reusable shape. A role is a slot in it: a kind, a rule that
//! makes the thing, and the method that checks it. A view is a query over
//! things. None of these name a domain. A new type starts unchecked; an
//! engineer checks it before anyone relies on it.

use serde::{Deserialize, Serialize};

use crate::kind::{KindRef, Library};
use crate::level::Level;
use crate::thing::{Model, Thing, ThingId};

/// How one input of a role's check is fed. `source` is data the checker
/// reads (`geometry.clear_span`, `flow in`, a project value). The core
/// stores it and does not interpret it. `worst` says which way a number
/// gets harder on the check: when one sheet covers several things, it is
/// fed the worst of their numbers (ADR 0049).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    pub input: String,
    pub source: String,
    #[serde(default)]
    pub worst: Worst,
}

/// Which end of a number is harder on a check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Worst {
    /// More is harder (a longer span, a bigger force). The usual case.
    #[default]
    High,
    /// Less is harder (a shorter length that has to resist the same force).
    Low,
}

impl Worst {
    pub fn word(self) -> &'static str {
        match self {
            Worst::High => "high",
            Worst::Low => "low",
        }
    }

    /// The worse of two numbers.
    pub fn pick(self, a: f64, b: f64) -> f64 {
        match self {
            Worst::High => a.max(b),
            Worst::Low => a.min(b),
        }
    }

    /// `a` is worse than `b`.
    pub fn worse(self, a: f64, b: f64) -> bool {
        match self {
            Worst::High => a > b,
            Worst::Low => a < b,
        }
    }
}

/// A slot in a type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    pub name: String,
    pub kind: KindRef,
    /// The rule that makes the thing. Opaque to the core.
    pub makes: String,
    /// Method or solver id. Empty until one is named.
    pub checked_by: Option<String>,
    pub feeds: Vec<Feed>,
}

/// A reusable subtree. `checked` is false until an engineer checks it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Type {
    pub id: String,
    pub name: String,
    /// Stand-ins in the shape (`$host`, `$end_a`).
    pub stand_ins: Vec<String>,
    pub roles: Vec<Role>,
    pub checked: bool,
}

impl Type {
    /// What a project shows while this type is still unchecked.
    pub fn issue(&self) -> Option<&'static str> {
        if self.checked {
            None
        } else {
            Some("unchecked until an engineer checks it")
        }
    }
}

/// A stored query: kind (or a descendant), rank, role name, and the thing
/// it must sit inside.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewQuery {
    pub kind: Option<KindRef>,
    pub level: Option<Level>,
    pub role: Option<String>,
    pub within: Option<ThingId>,
}

impl ViewQuery {
    pub fn matches(&self, thing: &Thing, model: &Model, library: &Library) -> bool {
        if let Some(level) = self.level
            && thing.level != level
        {
            return false;
        }
        if let Some(role) = &self.role
            && thing.plays.as_ref() != Some(role)
        {
            return false;
        }
        if let Some(kind) = &self.kind
            && !library.is_a(&thing.kind, kind)
        {
            return false;
        }
        if let Some(within) = &self.within
            && !model.within(&thing.id, within)
        {
            return false;
        }
        true
    }
}

/// Things in `model` that match `query`, in model order.
pub fn select<'a>(model: &'a Model, library: &Library, query: &ViewQuery) -> Vec<&'a Thing> {
    model
        .things
        .iter()
        .filter(|t| query.matches(t, model, library))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Kind;
    use crate::thing::Thing;

    #[test]
    fn an_unchecked_type_shows_a_finding_and_a_checked_one_does_not() {
        let open = Type {
            id: "t".into(),
            name: String::new(),
            stand_ins: vec!["$host".into()],
            roles: vec![Role {
                name: "$slot".into(),
                kind: KindRef::new("box"),
                makes: String::new(),
                checked_by: None,
                feeds: vec![],
            }],
            checked: false,
        };
        assert!(open.issue().is_some());
        let mut checked = open;
        checked.checked = true;
        assert!(checked.issue().is_none());
    }

    #[test]
    fn a_query_selects_descendants_inside_a_thing_playing_a_role() {
        let mut child = Kind::of("child");
        child.parents.push(KindRef::new("box"));
        let library = Library::new(vec![Kind::rectangular("box"), child]);
        let outer = Thing::new("outer", "box", Level::System);
        let mut inner = Thing::new("inner", "child", Level::Part);
        inner.parent = Some(ThingId::new("outer"));
        inner.plays = Some("$slot".into());
        let mut other = Thing::new("other", "child", Level::Part);
        other.plays = Some("$slot".into());
        let model = Model {
            things: vec![outer, inner, other],
        };
        let found = select(
            &model,
            &library,
            &ViewQuery {
                kind: Some(KindRef::new("box")),
                level: Some(Level::Part),
                role: Some("$slot".into()),
                within: Some(ThingId::new("outer")),
            },
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id.as_str(), "inner");
    }
}
