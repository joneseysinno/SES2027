//! The properties panel (ADR 0081): which values the graph needs from each
//! kind of find, and where each value came from. A value a person typed is
//! kept in the find's pick (`FindPick::set`) and wins; else what the
//! drawings said; else the office default, marked assumed. Where two sheets
//! disagreed, the architect's value was kept and the other is shown beside
//! it (`<key>.other`, written when sheets are combined).

use super::{FindDto, FindPick, FindShape};

/// Where a value came from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A person typed it here.
    Typed,
    /// Read off the drawings.
    Read,
    /// What a note or a label on the plans says (ADR 0082), with which.
    Note(String),
    /// Two sheets said different things: the architect's is used, the
    /// other is kept here with the sheet that said it.
    Conflict(String),
    /// Nothing said: the office default.
    Assumed,
    /// Nothing said and no default.
    Missing,
}

impl Source {
    pub fn word(&self) -> &'static str {
        match self {
            Source::Typed => "typed",
            Source::Read => "read",
            Source::Note(_) => "note",
            Source::Conflict(_) => "conflict",
            Source::Assumed => "assumed",
            Source::Missing => "missing",
        }
    }
}

/// One value the graph needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Field {
    /// The prop key on the find and, once built, on the thing.
    pub key: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    /// The office default (aj, 2026-12-15: 9 ft plate, 2x6 at 16").
    pub default: Option<f64>,
    /// Measured off the find's shape: shown, not typed (drag it instead).
    pub from_shape: bool,
    /// What it means and what uses it, for the input's info part.
    pub about: &'static str,
}

const fn f(key: &'static str, label: &'static str, unit: &'static str, default: Option<f64>, about: &'static str) -> Field {
    Field { key, label, unit, default, from_shape: false, about }
}

const fn shape(key: &'static str, label: &'static str, unit: &'static str, about: &'static str) -> Field {
    Field { key, label, unit, default: None, from_shape: true, about }
}

const WALL: &[Field] = &[
    f("plate_ft", "Plate height", "ft", Some(9.0), "Top of floor to top of plate. Build stands the wall this tall, unless the elevations gave both floor levels."),
    shape("thickness_in", "Thickness", "in", "Measured between the wall's lines on the plan. Drag the wall to change where it is."),
    f("stud_depth_in", "Stud depth", "in", Some(5.5), "Office default: 2x6 studs on exterior walls."),
    f("stud_spacing_in", "Stud spacing", "in", Some(16.0), "Office default: 16 in on center."),
];

const OPENING: &[Field] = &[
    shape("width_ft", "Width", "ft", "Along its wall, measured on the plan. Drag its ends to change it."),
    f("head_ft", "Head height", "ft", Some(80.0 / 12.0), "Floor to the top of the opening. Read off the elevations when they show it. Build hangs the opening from here."),
    f("height_ft", "Opening height", "ft", None, "Head down to sill (a door: down to the floor). Build uses it with the head height."),
];

const FLOOR: &[Field] = &[
    f("elev_ft", "Finish floor elevation", "ft", None, "From the level marks on the elevations and sections. A piece split off at a step has its own; walls and posts on it stand at it."),
    f("depth_in", "Framing depth", "in", Some(12.0), "Joist or truss depth. Kept on the floor for the sheets and checks."),
    f("spacing_in", "Framing spacing", "in", Some(16.0), "On center."),
];

const DECK: &[Field] = &[
    f("elev_ft", "Deck elevation", "ft", None, "Top of decking. For now a deck carries its elevation and framing only (aj, 2026-12-15)."),
    f("depth_in", "Joist depth", "in", Some(9.25), "A 2x10 to start."),
    f("spacing_in", "Joist spacing", "in", Some(16.0), "On center."),
];

const ROOF: &[Field] = &[
    f("spacing_in", "Member spacing", "in", None, "On center, of a roof you added. Blank: what the set's notes say, else 24 in for trusses and 16 in for rafters."),
    f("elev_ft", "Roof diaphragm elevation", "ft", None, "Its underside, on the same datum as the finish floors. Blank: the top of the walls under it. Split the roof where its plate steps."),
    f("eave_ft", "Eave overhang", "ft", None, "Past the wall at the low edge. The proposed roof is redrawn with it."),
    f("rake_ft", "Rake overhang", "ft", None, "Past the wall at the gable ends."),
];

const BAY: &[Field] = &[
    f("spacing_in", "Spacing", "in", Some(16.0), "On center. The plan draws every member at this spacing."),
    f("depth_in", "Depth", "in", None, "Member depth."),
    f("bears_ft", "Bearing height", "ft", None, "Main floor to its underside. Blank: the top of the walls drawn under it."),
];

const BEAM: &[Field] = &[
    f("depth_in", "Depth", "in", None, "Member depth. Its check sizes it when this is blank."),
    f("bears_ft", "Bearing height", "ft", None, "Main floor to its underside. Blank: the top of the walls drawn under its ends."),
];

const POST: &[Field] = &[
    f("height_ft", "Height", "ft", None, "Top of floor to the underside of what it holds. Blank: the storey's usual plate height."),
];

const FOOTING: &[Field] = &[
    shape("width_in", "Width", "in", "Measured on the plan."),
    f("depth_in", "Depth", "in", Some(10.0), "Footing thickness. Build makes the footing this deep."),
];

/// What a floor or a roof is made of (ADR 0201): the pick's key, and the
/// library's assemblies to choose from.
pub const MADE_OF: &str = "members";

pub fn made_of(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "floor" => &[("floor/wood-joists", "Joists and sheathing"), ("floor/concrete-slab-6", "Concrete slab")],
        "roof" => &[
            ("roof/gable-trusses", "Gable, trusses"),
            ("roof/hip-trusses", "Hip, trusses"),
            ("roof/gable-attic-trusses", "Gable, attic trusses"),
            ("roof/gable-rafters", "Gable, rafters"),
            ("roof/hip-rafters", "Hip, rafters"),
            ("roof/shed-rafters", "Shed, rafters"),
        ],
        _ => &[],
    }
}

/// The values a find of `kind` needs.
pub fn fields_for(kind: &str) -> &'static [Field] {
    match kind {
        "wall" | "support/stem-wall" => WALL,
        "floor/deck" => DECK,
        "floor" | "foundation" => FLOOR,
        "roof" => ROOF,
        "support/footing" => FOOTING,
        k if k.starts_with("void") || k.starts_with("filler") => OPENING,
        k if k.starts_with("member/column") => POST,
        "member/beam" | "system/beam" | "member/beam/header" | "member/beam/lintel" => BEAM,
        k if k.starts_with("member/") || k.starts_with("system/") => BAY,
        _ => &[],
    }
}

/// A value in words that decides what a find is on the sheets (ADR 0173).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WordField {
    pub key: &'static str,
    pub label: &'static str,
    pub about: &'static str,
}

/// The words a find of `kind` needs: a mark, a post's size, a product.
pub fn words_for(kind: &str) -> Option<WordField> {
    let w = |key, label, about| Some(WordField { key, label, about });
    match kind {
        "hardware/hold-down" => w("product", "Product", "As the plan calls it (STHD14, HDU5)."),
        k if k.starts_with("member/column") => w("size", "Size", "As the plan calls it (6x6 DF#2). Its check starts from it."),
        "support/footing" => w("mark", "Mark", "As the schedule has it (F18, S24). Its size and steel come from there."),
        k if k.starts_with("member/beam") && !["joist", "rafter", "stringer"].iter().any(|x| k.contains(x)) => w("mark", "Mark", "As the schedule has it (B2-3). Beams with one mark share one check and one size."),
        "system/beam" => w("mark", "Mark", "As the schedule has it (B2-3). Beams with one mark share one check and one size."),
        _ => None,
    }
}

/// The words already in the set under `key`, to choose from.
pub fn words_used<'a>(finds: impl Iterator<Item = &'a FindDto>, picks: &[FindPick], key: &str) -> Vec<String> {
    let typed = picks.iter().filter_map(|p| p.value(key));
    let all: std::collections::BTreeSet<&str> = finds.filter_map(|f| f.prop(key)).chain(typed).map(str::trim).filter(|v| !v.is_empty()).collect();
    all.into_iter().map(str::to_string).collect()
}

/// A shape-measured value, in the field's unit.
fn measured(key: &str, find: &FindDto, pick: Option<&FindPick>) -> Option<f64> {
    let g = pick.and_then(|p| p.moved.clone()).unwrap_or_else(|| find.shape.clone());
    let b = g.bounds();
    match (key, &g) {
        ("thickness_in", FindShape::Line { width, .. }) => Some(width * 12.0),
        ("width_ft", FindShape::Line { a, b: e, .. }) => Some(((e[0] - a[0]).powi(2) + (e[1] - a[1]).powi(2)).sqrt()),
        ("width_in", FindShape::Line { width, .. }) => Some(width * 12.0),
        ("width_in", FindShape::Rect { .. }) => Some((b[2] - b[0]).min(b[3] - b[1]) * 12.0),
        _ => None,
    }
}

/// A field's value and where it came from. `known` is what the set's
/// facts give for this find (its floor's elevation), used when the find
/// itself says nothing.
pub fn value_of(field: &Field, find: &FindDto, pick: Option<&FindPick>, known: Option<f64>) -> (Option<f64>, Source) {
    let num = |v: &str| v.trim().parse::<f64>().ok();
    if field.from_shape {
        return (measured(field.key, find, pick), Source::Read);
    }
    if let Some(v) = pick.and_then(|p| p.value(field.key)).and_then(num) {
        return (Some(v), Source::Typed);
    }
    if let Some(v) = find.prop(field.key).and_then(num) {
        if let Some(from) = find.prop(&format!("{}.from", field.key)) {
            return (Some(v), Source::Note(from.to_string()));
        }
        let other = format!("{}.other", field.key);
        return match find.prop(&other) {
            Some(o) => (Some(v), Source::Conflict(o.to_string())),
            None => (Some(v), Source::Read),
        };
    }
    if let Some(v) = known {
        return (Some(v), Source::Read);
    }
    match field.default {
        Some(d) => (Some(d), Source::Assumed),
        None => (None, Source::Missing),
    }
}

/// Several finds selected: one value when they agree (shown and typed
/// over together), else none.
pub fn shared(values: &[Option<f64>]) -> Option<f64> {
    let first = values.first().copied().flatten()?;
    values.iter().all(|v| v.is_some_and(|x| (x - first).abs() < 1e-6)).then_some(first)
}

/// Props two sheets of one storey may disagree on, worth showing: the
/// ones the panel offers. Line weights and layers differ between offices
/// and say nothing about the building.
pub fn worth_a_conflict(key: &str) -> bool {
    [WALL, OPENING, FLOOR, DECK, ROOF, BAY, BEAM, POST, FOOTING].iter().any(|fs| fs.iter().any(|f| f.key == key && !f.from_shape))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::Status;
    use ses_ports::NodeRef;

    fn wall(props: Vec<(&str, &str)>) -> FindDto {
        FindDto {
            id: NodeRef::new(54, 1),
            key: "W1".into(),
            proposed: "wall".into(),
            confidence: 0.9,
            why: String::new(),
            shape: FindShape::Line { a: [0.0, 0.0], b: [12.0, 0.0], width: 0.5 },
            host: None,
            props: props.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            made: None,
        }
    }

    #[test]
    fn typed_beats_read_beats_known_beats_default() {
        let plate = fields_for("wall")[0];
        assert_eq!(plate.key, "plate_ft");
        let w = wall(vec![]);
        assert_eq!(value_of(&plate, &w, None, None), (Some(9.0), Source::Assumed));
        assert_eq!(value_of(&plate, &w, None, Some(8.0)), (Some(8.0), Source::Read));
        let w = wall(vec![("plate_ft", "10")]);
        assert_eq!(value_of(&plate, &w, None, Some(8.0)), (Some(10.0), Source::Read));
        let mut p = FindPick::new(w.id, Status::Unchecked, "wall");
        p.set.push(("plate_ft".into(), "8.5".into()));
        assert_eq!(value_of(&plate, &w, Some(&p), None), (Some(8.5), Source::Typed));
    }

    #[test]
    fn a_disagreement_keeps_the_architects_value_and_shows_the_other() {
        let plate = fields_for("wall")[0];
        let w = wall(vec![("plate_ft", "9"), ("plate_ft.other", "10 (S-2)")]);
        assert_eq!(value_of(&plate, &w, None, None), (Some(9.0), Source::Conflict("10 (S-2)".into())));
        assert!(worth_a_conflict("plate_ft"));
        assert!(!worth_a_conflict("line_weight_pt"));
        assert!(!worth_a_conflict("thickness_in"));
    }

    #[test]
    fn a_value_from_the_notes_says_which_note() {
        let studs = fields_for("wall")[2];
        let w = wall(vec![("stud_depth_in", "3.5"), ("stud_depth_in.from", "S-1 note 4: ...")]);
        assert_eq!(value_of(&studs, &w, None, None), (Some(3.5), Source::Note("S-1 note 4: ...".into())));
    }

    #[test]
    fn measured_values_come_off_the_shape() {
        let fs = fields_for("wall");
        let w = wall(vec![]);
        assert_eq!(value_of(&fs[1], &w, None, None), (Some(6.0), Source::Read));
        let door = FindDto { proposed: "filler/door".into(), ..wall(vec![]) };
        assert_eq!(value_of(&fields_for("filler/door")[0], &door, None, None).0, Some(12.0));
    }

    #[test]
    fn every_kind_a_person_checks_has_its_values() {
        for k in ["wall", "support/stem-wall", "floor", "floor/deck", "roof", "support/footing", "filler/window", "void/opening", "member/truss", "member/beam", "member/column/post"] {
            assert!(!fields_for(k).is_empty(), "{k}");
        }
        assert_eq!(shared(&[Some(9.0), Some(9.0)]), Some(9.0));
        assert_eq!(shared(&[Some(9.0), Some(8.0)]), None);
        assert_eq!(shared(&[None]), None);
    }
}
