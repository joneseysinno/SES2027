//! What the set's words say things are built of (ADR 0082), and which
//! finds each applies to. A note is a node of its own; which walls, floors
//! and roofs it covers is worked out here from what it is about and, for a
//! label drawn on a plan, where it sits, so a find added, moved or combined
//! later is covered the same way.
//!
//! The narrower word wins: a label beside the thing, then a note about a
//! shear, exterior or interior wall, then a note about walls, floors or
//! roofs in general, then the office default. A value read on the find
//! itself, or typed by a person, beats them all.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;

use super::{FindDto, ScanViewDto, Status, frame, is_layout};

/// One note read as an assembly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteDto {
    pub id: NodeRef,
    /// "S-1", or "Page 3".
    pub sheet: String,
    pub heading: String,
    /// "4" for general note 4; empty for a label on a plan.
    pub number: String,
    pub text: String,
    /// "wall", "shear wall", "exterior wall", "interior wall", "header",
    /// "floor", "roof", "deck", "footing".
    pub scope: String,
    pub values: Vec<(String, String)>,
    pub status: Status,
    /// A label: the view it is drawn on and where, ft in that view.
    pub on: Option<(NodeRef, [f64; 2])>,
}

/// A person's word on a note (kept on the note).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotePick {
    pub id: NodeRef,
    pub status: Status,
}

/// How a note came to cover a find.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum How {
    /// Drawn beside it on the plan.
    Label,
    /// Its words name this kind of wall (shear, exterior, interior).
    Narrow,
    /// Its words name walls, floors or roofs in general.
    Scope,
}

impl How {
    pub fn word(self) -> &'static str {
        match self {
            How::Label => "label beside it",
            How::Narrow => "note",
            How::Scope => "note",
        }
    }
}

fn is_wall(kind: &str) -> bool {
    kind == "wall" || kind == "support/stem-wall"
}

/// Does a note about `scope` cover this find? (`shear` is the wall's role
/// as the proposal sees it.)
pub fn covers(scope: &str, kind: &str, f: &FindDto, shear: bool) -> Option<How> {
    let plan = f.prop("plan").unwrap_or("");
    let bay = kind.starts_with("member/") && !kind.contains("header") && !kind.contains("lintel");
    let yes = match scope {
        "shear wall" => is_wall(kind) && shear,
        "exterior wall" => is_wall(kind) && f.prop("exterior") == Some("true"),
        "interior wall" => kind == "wall" && f.prop("exterior") != Some("true"),
        "wall" => is_wall(kind),
        "header" => kind.contains("header"),
        "floor" => kind == "floor" || bay && plan.starts_with("floor"),
        "roof" => kind == "roof" || bay && plan == "roof",
        "deck" => kind == "floor/deck",
        "footing" => kind == "support/footing",
        _ => false,
    };
    yes.then_some(if matches!(scope, "shear wall" | "exterior wall" | "interior wall") { How::Narrow } else { How::Scope })
}

/// Which family of finds a label may sit beside.
fn label_fits(scope: &str, kind: &str) -> bool {
    match scope {
        // A framing label on a plan is about the framing that plan's walls
        // carry, never the plan's own floor.
        "floor" | "roof" | "deck" => kind.starts_with("member/") && !kind.contains("header") && !kind.contains("lintel") || kind == "floor/deck",
        "header" => kind.contains("header") || kind.contains("lintel"),
        "footing" => kind == "support/footing",
        _ => is_wall(kind),
    }
}

/// How far a point is from a find, ft: 0 inside a box, else to its line.
fn distance(f: &FindDto, p: [f64; 2]) -> f64 {
    let b = f.shape.bounds();
    let dx = (b[0] - p[0]).max(p[0] - b[2]).max(0.0);
    let dy = (b[1] - p[1]).max(p[1] - b[3]).max(0.0);
    dx.hypot(dy)
}

/// For each find, the notes that cover it, best first: (note, how).
/// `kinds` is each find's kind now (a person's, else the reader's);
/// `shear` the walls the proposal takes as shear walls. Discarded notes
/// cover nothing.
pub fn applies(views: &[ScanViewDto], notes: &[NoteDto], kinds: &BTreeMap<NodeRef, String>, shear: &BTreeMap<NodeRef, bool>, storeys: &[frame::FrameStorey]) -> BTreeMap<NodeRef, Vec<(NodeRef, How)>> {
    let mut out: BTreeMap<NodeRef, Vec<(NodeRef, How)>> = BTreeMap::new();
    let kind = |f: &FindDto| kinds.get(&f.id).cloned().unwrap_or_else(|| f.proposed.clone());
    let layout = views.iter().find(|v| is_layout(&v.title));
    for n in notes.iter().filter(|n| n.status != Status::Rejected) {
        match n.on {
            Some((vid, at)) => {
                // A label: the nearest find of its family on its plan, or
                // among the framing that plan carries, within 4 ft.
                let Some(v) = views.iter().find(|v| v.id == vid) else { continue };
                let mut cands: Vec<(&FindDto, [f64; 2])> = v.finds.iter().map(|f| (f, at)).collect();
                if let (Some(l), Some(k)) = (layout, storeys.iter().position(|s| s.title == v.title)) {
                    // Layout finds sit in the set's frame; the label in the plan's.
                    let p = [at[0] + v.offset[0], at[1] + v.offset[1]];
                    cands.extend(l.finds.iter().filter(|f| f.prop("plan").and_then(|pl| frame::carried_by(storeys, pl)) == Some(k)).map(|f| (f, p)));
                }
                let best = cands
                    .into_iter()
                    .filter(|(f, _)| label_fits(&n.scope, &kind(f)))
                    .map(|(f, p)| (f.id, distance(f, p)))
                    .filter(|(_, d)| *d <= 4.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((id, _)) = best {
                    out.entry(id).or_default().push((n.id, How::Label));
                }
            }
            None => {
                for f in views.iter().flat_map(|v| &v.finds) {
                    if let Some(h) = covers(&n.scope, &kind(f), f, shear.get(&f.id).copied().unwrap_or(false)) {
                        out.entry(f.id).or_default().push((n.id, h));
                    }
                }
            }
        }
    }
    for v in out.values_mut() {
        v.sort_by_key(|(_, h)| *h);
        v.dedup_by_key(|(n, _)| *n);
    }
    out
}

/// The values the notes give each find, best note first per key, with
/// where each came from (`<key>.from` = "S-1 note 4: ..."). Keys the find
/// already has are left alone: what was read on it wins.
pub fn values(views: &[ScanViewDto], notes: &[NoteDto], cover: &BTreeMap<NodeRef, Vec<(NodeRef, How)>>) -> BTreeMap<NodeRef, Vec<(String, String)>> {
    let by: BTreeMap<NodeRef, &NoteDto> = notes.iter().map(|n| (n.id, n)).collect();
    let mut out = BTreeMap::new();
    for f in views.iter().flat_map(|v| &v.finds) {
        let Some(list) = cover.get(&f.id) else { continue };
        let mut got: Vec<(String, String)> = Vec::new();
        for (nid, how) in list {
            let Some(n) = by.get(nid) else { continue };
            for (k, v) in &n.values {
                if f.prop(k).is_some() || got.iter().any(|(x, _)| x == k) {
                    continue;
                }
                got.push((k.clone(), v.clone()));
                got.push((format!("{k}.from"), source_line(n, *how)));
            }
        }
        if !got.is_empty() {
            out.insert(f.id, got);
        }
    }
    out
}

/// "S-1 general note 4 (WOOD FRAMING): 2x6 STUDS @ 16" O.C." — short.
pub fn source_line(n: &NoteDto, how: How) -> String {
    let what = if n.number.is_empty() {
        format!("{} {}", n.sheet, how.word())
    } else if n.heading.is_empty() {
        format!("{} note {}", n.sheet, n.number)
    } else {
        format!("{} {} note {}", n.sheet, n.heading.to_lowercase(), n.number)
    };
    let text: String = n.text.chars().take(90).collect();
    format!("{what}: {text}{}", if n.text.chars().count() > 90 { "..." } else { "" })
}

/// The roles an assembly of `scope` has, (role, kind path): the things
/// built as it play them (ADR 0082, step 4).
fn roles_of(scope: &str) -> &'static [(&'static str, &'static str)] {
    match scope {
        "wall" | "shear wall" | "exterior wall" | "interior wall" => &[("wall", "wall"), ("stem wall", "support/stem-wall")],
        "floor" => &[("floor", "floor"), ("joists", "member/beam/joist"), ("trusses", "member/truss"), ("framing", "member")],
        "roof" => &[("roof", "roof"), ("rafters", "member/beam/rafter"), ("joists", "member/beam/joist"), ("trusses", "member/truss"), ("framing", "member")],
        "header" => &[("header", "member/beam/header")],
        "deck" => &[("deck", "floor/deck"), ("joists", "member/beam/joist"), ("framing", "member")],
        "footing" => &[("footing", "support/footing")],
        _ => &[],
    }
}

/// The role a thing of `kind` plays in an assembly of `scope`.
pub fn role_for(scope: &str, kind: &str) -> Option<&'static str> {
    let rs = roles_of(scope);
    rs.iter().find(|(_, k)| *k == kind).or_else(|| rs.iter().find(|(_, k)| kind.starts_with(&format!("{k}/")))).map(|(r, _)| *r)
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_ascii_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '.' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// An accepted note as a shared type (ADR 0082, step 4): its id comes
/// from what it says, so the same assembly on two sets, or two projects,
/// is one type. Its values are each role's `makes`. It starts unchecked,
/// like every new type, until an engineer checks it.
pub fn assembly_type(n: &NoteDto) -> ses_system::Type {
    let vals: Vec<String> = n.values.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let words: Vec<String> = n.values.iter().map(|(k, v)| format!("{} {v}", k.trim_end_matches("_in").replace('_', " "))).collect();
    let scope = {
        let mut c = n.scope.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    ses_system::Type {
        id: format!("assembly/{}/{}", slug(&n.scope), slug(&vals.join(" "))),
        name: format!("{scope}: {}", words.join(", ")),
        stand_ins: Vec::new(),
        roles: roles_of(&n.scope)
            .iter()
            .map(|(r, k)| ses_system::Role { name: (*r).to_string(), kind: ses_system::KindRef::new(*k), makes: vals.join("; "), checked_by: None, feeds: Vec::new() })
            .collect(),
        checked: false,
    }
}

/// For each find, the accepted note it is built as: the best accepted one
/// that covers it.
pub fn built_as(notes: &[NoteDto], cover: &BTreeMap<NodeRef, Vec<(NodeRef, How)>>) -> BTreeMap<NodeRef, NodeRef> {
    cover
        .iter()
        .filter_map(|(f, list)| list.iter().find(|(n, _)| notes.iter().any(|x| x.id == *n && x.status == Status::Confirmed)).map(|(n, _)| (*f, *n)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::FindShape;

    fn n(i: u128) -> NodeRef {
        NodeRef::new(54, i)
    }

    fn find(i: u128, kind: &str, shape: FindShape, props: &[(&str, &str)]) -> FindDto {
        FindDto { id: n(i), key: format!("K{i}"), proposed: kind.into(), confidence: 0.9, why: String::new(), shape, host: None, props: props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), made: None }
    }

    fn note(i: u128, scope: &str, values: &[(&str, &str)], on: Option<(NodeRef, [f64; 2])>) -> NoteDto {
        NoteDto { id: NodeRef::new(73, i), sheet: "S-1".into(), heading: "WOOD FRAMING".into(), number: if on.is_some() { String::new() } else { "4".into() }, text: "words".into(), scope: scope.into(), values: values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), status: Status::Unchecked, on }
    }

    fn view(id: u128, title: &str, finds: Vec<FindDto>) -> ScanViewDto {
        ScanViewDto { id: NodeRef::new(53, id), sheet: "A1".into(), page: 1, title: title.into(), scale_text: String::new(), source: "cad".into(), size: [40.0, 30.0], finds, lines: vec![], notes: vec![], offset: [0.0, 0.0], file: String::new() }
    }

    fn line(a: [f64; 2], b: [f64; 2]) -> FindShape {
        FindShape::Line { a, b, width: 0.5 }
    }

    #[test]
    fn the_narrower_note_wins_and_a_label_beats_both() {
        let ext = find(1, "wall", line([0.0, 0.0], [40.0, 0.0]), &[("exterior", "true")]);
        let int = find(2, "wall", line([10.0, 0.0], [10.0, 30.0]), &[("exterior", "false")]);
        let bay = find(3, "member/beam/joist", FindShape::Rect { x0: 0.0, y0: 0.0, x1: 20.0, y1: 30.0 }, &[("plan", "floor:SECOND FLOOR PLAN")]);
        let v = view(1, "MAIN FLOOR PLAN", vec![ext, int, bay]);
        let notes = vec![
            note(1, "wall", &[("stud_depth_in", "3.5"), ("stud_spacing_in", "16")], None),
            note(2, "exterior wall", &[("stud_depth_in", "5.5")], None),
            note(3, "floor", &[("spacing_in", "19.2")], None),
            note(4, "floor", &[("spacing_in", "16"), ("depth_in", "11.25")], Some((NodeRef::new(53, 1), [5.0, 8.0]))),
            NoteDto { status: Status::Rejected, ..note(5, "interior wall", &[("stud_depth_in", "1.5")], None) },
        ];
        let kinds = BTreeMap::new();
        let cover = applies(std::slice::from_ref(&v), &notes, &kinds, &BTreeMap::new(), &[]);
        let vals = values(std::slice::from_ref(&v), &notes, &cover);
        let get = |f: u128, k: &str| vals.get(&n(f)).and_then(|vs| vs.iter().find(|(x, _)| x == k)).map(|(_, v)| v.as_str());
        assert_eq!(get(1, "stud_depth_in"), Some("5.5"));
        assert_eq!(get(1, "stud_spacing_in"), Some("16"));
        // The discarded interior note covers nothing.
        assert_eq!(get(2, "stud_depth_in"), Some("3.5"));
        assert_eq!(get(3, "spacing_in"), Some("16"));
        assert_eq!(get(3, "depth_in"), Some("11.25"));
        assert!(get(3, "spacing_in.from").unwrap().starts_with("S-1 label beside it"));
        assert!(get(1, "stud_depth_in.from").unwrap().starts_with("S-1 wood framing note 4"));
    }

    #[test]
    fn what_the_find_says_beats_the_notes() {
        let w = find(1, "wall", line([0.0, 0.0], [40.0, 0.0]), &[("stud_depth_in", "7.25")]);
        let v = view(1, "MAIN FLOOR PLAN", vec![w]);
        let notes = vec![note(1, "wall", &[("stud_depth_in", "5.5")], None)];
        let cover = applies(std::slice::from_ref(&v), &notes, &BTreeMap::new(), &BTreeMap::new(), &[]);
        assert!(values(std::slice::from_ref(&v), &notes, &cover).is_empty());
    }

    #[test]
    fn an_accepted_note_is_a_type_its_things_play_roles_in() {
        let mut ext = note(1, "exterior wall", &[("stud_depth_in", "5.5"), ("stud_spacing_in", "16")], None);
        let t = assembly_type(&ext);
        assert_eq!(t.id, "assembly/exterior-wall/stud-depth-in-5.5-stud-spacing-in-16");
        assert_eq!(t.name, "Exterior wall: stud depth 5.5, stud spacing 16");
        assert!(!t.checked);
        assert_eq!(role_for("exterior wall", "wall"), Some("wall"));
        assert_eq!(role_for("floor", "member/beam/joist"), Some("joists"));
        assert_eq!(role_for("floor", "member/beam"), Some("framing"));
        assert_eq!(role_for("header", "wall"), None);
        // Only accepted notes are built as.
        let cover: BTreeMap<NodeRef, Vec<(NodeRef, How)>> = [(n(1), vec![(ext.id, How::Narrow)])].into_iter().collect();
        assert!(built_as(std::slice::from_ref(&ext), &cover).is_empty());
        ext.status = Status::Confirmed;
        assert_eq!(built_as(std::slice::from_ref(&ext), &cover).get(&n(1)), Some(&ext.id));
    }

    #[test]
    fn a_label_too_far_from_anything_covers_nothing() {
        let w = find(1, "wall", line([0.0, 0.0], [40.0, 0.0]), &[]);
        let v = view(1, "MAIN FLOOR PLAN", vec![w]);
        let notes = vec![note(1, "wall", &[("material", "ICF")], Some((NodeRef::new(53, 1), [20.0, 10.0]))), note(2, "wall", &[("material", "ICF")], Some((NodeRef::new(53, 1), [20.0, 2.0])))];
        let cover = applies(std::slice::from_ref(&v), &notes, &BTreeMap::new(), &BTreeMap::new(), &[]);
        assert_eq!(cover.get(&n(1)).map(|v| v.len()), Some(1));
        assert_eq!(cover[&n(1)][0].0, NodeRef::new(73, 2));
    }
}
