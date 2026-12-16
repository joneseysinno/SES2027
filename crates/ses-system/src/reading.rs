//! Numbers a check reads from the system (system-core plan, step 7).
//!
//! A check does not copy a size into its input by hand. Its input names a
//! reading of a thing (`clear_span`), and the reading answers the number and
//! every thing it came from, so the check goes stale when any of them
//! changes and only then.
//!
//! The readings are geometry, not domain words:
//!
//! | reading | is |
//! |---|---|
//! | `size.x`, `size.y`, `size.z` | the thing's own box |
//! | `clear_span` | the x size of the thing it runs along (`rel.along`) |
//! | `span` | `clear_span` plus the thing's own `bearing` property |
//!
//! `bearing` is a length as typed ("3\"", "1 1/2\""). A bare number is
//! inches.

use ses_units::{Length, System};

use crate::thing::{Model, Thing, ThingId};
use crate::vocab::Meaning;

/// What a check can read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Size(usize),
    ClearSpan,
    Span,
}

impl Reading {
    pub const ALL: [Reading; 5] = [
        Reading::Size(0),
        Reading::Size(1),
        Reading::Size(2),
        Reading::ClearSpan,
        Reading::Span,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Reading::Size(0) => "size.x",
            Reading::Size(1) => "size.y",
            Reading::Size(_) => "size.z",
            Reading::ClearSpan => "clear_span",
            Reading::Span => "span",
        }
    }

    pub fn from_id(id: &str) -> Option<Reading> {
        Reading::ALL.into_iter().find(|r| r.id() == id)
    }
}

/// A reading's number and the things it came from (the thing itself
/// included when its own fields were read).
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub value: Length,
    pub from: Vec<ThingId>,
}

fn get<'a>(model: &'a Model, id: &ThingId) -> Result<&'a Thing, String> {
    model
        .get(id)
        .ok_or_else(|| format!("{id} is not in this system"))
}

/// The thing `thing` runs along.
fn along<'a>(model: &'a Model, thing: &Thing) -> Result<&'a Thing, String> {
    let to = thing
        .rels
        .iter()
        .find(|c| c.meaning == Meaning::Along)
        .map(|c| &c.to)
        .ok_or_else(|| format!("{} runs along nothing, so it has no clear span", thing.id))?;
    get(model, to)
}

/// Read `reading` of `thing`.
pub fn read(model: &Model, thing: &ThingId, reading: Reading) -> Result<Read, String> {
    let t = get(model, thing)?;
    Ok(match reading {
        Reading::Size(axis) => Read {
            value: t.body.sizes()[axis.min(2)],
            from: vec![t.id.clone()],
        },
        Reading::ClearSpan => {
            let over = along(model, t)?;
            Read {
                value: over.body.sizes()[0],
                from: vec![over.id.clone()],
            }
        }
        Reading::Span => {
            let over = along(model, t)?;
            let bearing = match t.props.get("bearing").map(|b| b.trim()) {
                None | Some("") => Length::ZERO,
                Some(text) => ses_units::parse(text, System::Imperial)
                    .map_err(|e| format!("{}: bearing \"{text}\": {e}", t.id))?,
            };
            Read {
                value: over.body.sizes()[0] + bearing,
                from: vec![over.id.clone(), t.id.clone()],
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Body, Constraint, Level};

    fn model() -> Model {
        let mut gap = Thing::new("gap", "void", Level::Element);
        gap.body = Body::new_box(Length::feet(6), Length::inches(6), Length::feet(7));
        let mut over = Thing::new("over", "member", Level::Element);
        over.props.insert("bearing".into(), "3\"".into());
        over.rels.push(Constraint {
            meaning: Meaning::Along,
            own_face: String::new(),
            to: ThingId::new("gap"),
            face: String::new(),
            offset: Length::ZERO,
            locked: false,
            said: Default::default(),
        });
        Model {
            things: vec![gap, over],
        }
    }

    #[test]
    fn span_is_what_it_runs_along_plus_its_bearing() {
        let m = model();
        let clear = read(&m, &ThingId::new("over"), Reading::ClearSpan).unwrap();
        assert_eq!(clear.value, Length::feet(6));
        assert_eq!(clear.from, vec![ThingId::new("gap")]);
        let span = read(&m, &ThingId::new("over"), Reading::Span).unwrap();
        assert_eq!(span.value, Length::feet(6) + Length::inches(3));
        assert_eq!(span.from, vec![ThingId::new("gap"), ThingId::new("over")]);
        assert!(read(&m, &ThingId::new("gap"), Reading::Span).is_err());
        for r in Reading::ALL {
            assert_eq!(Reading::from_id(r.id()), Some(r));
        }
    }
}
