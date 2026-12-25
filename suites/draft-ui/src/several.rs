//! Several things picked at once (ADR 0205): which ones a click, a dragged
//! box or a list means, the bar that says what is picked, and the panel that
//! changes what they share. The window holds the picks and runs the commands.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use ses_ports::{NodeRef, SystemFunction};
use ses_ui::{use_action, use_api};
use suite_draft::client;
use suite_draft::dto::*;

use crate::commands::Tree;
use crate::nest::{Role, role};
use crate::systems_panel::{saved, subject, within};

/// What a picked id is, for counting and narrowing: "Walls".
fn sort_of(d: &DrawnDto, id: &str) -> Option<String> {
    if let Some(t) = d.things.iter().find(|t| t.id == id) {
        let r = role(t);
        return Some(if r == Role::Other && !t.kind_name.is_empty() { t.kind_name.clone() } else { r.name().into() });
    }
    if d.pieces.iter().any(|p| p.id == id) {
        return Some("Shapes you pulled".into());
    }
    d.assemblies.iter().any(|a| a.id == id).then(|| d.words.assembly.clone())
}

/// The picks by what they are, in the order they were first picked.
pub fn kinds(d: &DrawnDto, picks: &[String]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for id in picks {
        let Some(k) = sort_of(d, id) else { continue };
        match out.iter_mut().find(|o| o.0 == k) {
            Some(o) => o.1.push(id.clone()),
            None => out.push((k, vec![id.clone()])),
        }
    }
    out
}

/// "6 walls", "1 floor".
fn counted(n: usize, kind: &str) -> String {
    let k = kind.to_lowercase();
    let one = match k.as_str() {
        _ if n != 1 => None,
        "doors and windows" => Some("door or window".to_string()),
        "shapes you pulled" => Some("shape you pulled".into()),
        _ => k.strip_suffix("ies").map(|s| format!("{s}y")).or_else(|| k.strip_suffix('s').map(String::from)),
    };
    format!("{n} {}", one.unwrap_or(k))
}

/// "6 walls", or "8 picked" when they are not all one kind.
pub fn called(d: &DrawnDto, picks: &[String]) -> String {
    match kinds(d, picks).as_slice() {
        [(k, l)] => counted(l.len(), k),
        _ => format!("{} picked", picks.len()),
    }
}

fn name_of(d: &DrawnDto, id: &str) -> String {
    let thing = d.things.iter().find(|t| t.id == id).map(|t| &t.name);
    let piece = || d.pieces.iter().find(|p| p.id == id).map(|p| &p.name);
    let made = || d.assemblies.iter().find(|a| a.id == id).map(|a| &a.name);
    thing.or_else(piece).or_else(made).cloned().unwrap_or_default()
}

/// The picks that are still in the model.
pub fn still(d: &DrawnDto, picks: &[String]) -> Vec<String> {
    picks.iter().filter(|p| sort_of(d, p).is_some()).cloned().collect()
}

/// `id` in, or out when it was in.
pub fn toggled(mut picks: Vec<String>, id: &str) -> Vec<String> {
    match picks.iter().position(|p| p == id) {
        Some(i) => drop(picks.remove(i)),
        None => picks.push(id.into()),
    }
    picks
}

/// `picks` and `more`, each once.
pub fn joined(mut picks: Vec<String>, more: impl IntoIterator<Item = String>) -> Vec<String> {
    for m in more {
        if !picks.contains(&m) {
            picks.push(m);
        }
    }
    picks
}

/// The rows from `from` to `to`, either way round. `to` comes last: it is
/// where the next one goes on from.
pub fn between(rows: &[String], from: &str, to: &str) -> Vec<String> {
    let at = |k: &str| rows.iter().position(|r| r == k);
    match (at(from), at(to)) {
        (Some(a), Some(b)) if a <= b => rows[a..=b].to_vec(),
        (Some(a), Some(b)) => rows[b..=a].iter().rev().cloned().collect(),
        _ => vec![to.into()],
    }
}

/// Every one like the picks: made from the same design, or, for what has
/// none, of the same kind; a pulled shape of the same profile.
pub fn like(d: &DrawnDto, picks: &[String]) -> Vec<String> {
    let things: Vec<&DrawnThingDto> = d.things.iter().filter(|t| picks.contains(&t.id)).collect();
    let pieces: BTreeSet<&str> = d.pieces.iter().filter(|p| picks.contains(&p.id)).map(|p| p.name.as_str()).collect();
    let same = |t: &DrawnThingDto| things.iter().any(|o| if o.proto.is_some() { o.proto == t.proto } else { t.proto.is_none() && o.kind == t.kind });
    let more = d.things.iter().filter(|t| same(t)).map(|t| t.id.clone());
    let more = more.chain(d.pieces.iter().filter(|p| pieces.contains(p.name.as_str())).map(|p| p.id.clone()));
    joined(picks.to_vec(), more)
}

/// What a dragged box can pick while `tree` is open.
pub fn boxable(d: &DrawnDto, tree: Option<Tree>) -> Vec<String> {
    let may = |r: Role| match tree {
        _ if r == Role::Detail => false,
        Some(t @ (Tree::Assemblies | Tree::Members)) => r.level() == t,
        // A door goes with its wall.
        _ => r != Role::Opening,
    };
    let shapes = d.pieces.iter().filter(|_| tree != Some(Tree::Assemblies)).map(|p| p.id.clone());
    d.things.iter().filter(|t| may(role(t))).map(|t| t.id.clone()).chain(shapes).collect()
}

/// The eight corners of the box round node `key` and all inside it, turned
/// as it is turned: x, y, z in inches, one after another.
pub fn corners(s: &ses_view::Scene, key: &str) -> Option<Vec<f64>> {
    let top = s.nodes.iter().position(|n| n.key == key)?;
    let frame = s.nodes[top].frame;
    let back = frame.inverse();
    let mut inside = vec![false; s.nodes.len()];
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let eight = |lo: [f64; 3], hi: [f64; 3]| (0..8).map(move |i| [0, 1, 2].map(|a| if i >> a & 1 == 0 { lo[a] } else { hi[a] }));
    // A parent comes before what is in it.
    for (i, n) in s.nodes.iter().enumerate().skip(top) {
        inside[i] = i == top || n.parent.is_some_and(|p| inside[p as usize]);
        let Some((a, b)) = n.bounds().filter(|_| inside[i]) else { continue };
        let own = back.then(n.frame);
        for c in eight(a.to_array(), b.to_array()) {
            let at = (own.rot * glam::DVec3::from_array(c) + own.pos.q()).to_array();
            for k in 0..3 {
                lo[k] = lo[k].min(at[k]);
                hi[k] = hi[k].max(at[k]);
            }
        }
    }
    let q = ses_units::length::Q_PER_IN as f64;
    lo[0].is_finite().then(|| {
        eight(lo, hi).flat_map(|c| ((frame.rot * glam::DVec3::from_array(c) + frame.pos.q()) / q).to_array()).collect()
    })
}

/// A box dragged over the picture, canvas px.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Dragged {
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    /// What it touches counts, not only what is all inside: it was dragged
    /// to the left.
    pub touching: bool,
}

impl Dragged {
    pub fn read(json: &str) -> Option<Dragged> {
        let [x0, y0, x1, y1] = serde_json::from_str::<[f64; 4]>(json).ok()?;
        Some(Dragged { lo: [x0.min(x1), y0.min(y1)], hi: [x0.max(x1), y0.max(y1)], touching: x1 < x0 })
    }

    /// Whether it picks what shows with its corners at `px` (x, y, x, y ..).
    /// Empty: part of it is behind the eye, so it is not picked.
    pub fn takes(&self, px: &[f64]) -> bool {
        let pts: Vec<[f64; 2]> = px.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
        if pts.is_empty() {
            return false;
        }
        if !self.touching {
            return pts.iter().all(|p| (0..2).all(|a| p[a] >= self.lo[a] && p[a] <= self.hi[a]));
        }
        let rect = [self.lo, [self.hi[0], self.lo[1]], self.hi, [self.lo[0], self.hi[1]]];
        let apart = |n: [f64; 2]| {
            let span = |l: &[[f64; 2]]| l.iter().map(|p| p[0] * n[0] + p[1] * n[1]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, v| (s.0.min(v), s.1.max(v)));
            let (a, b) = (span(&pts), span(&rect));
            a.1 < b.0 || b.1 < a.0
        };
        // Two flat outlines are apart only if a side of one has the other all
        // beyond it. Every side of the outline is a line through two corners.
        let sides = pts.iter().enumerate().flat_map(|(i, p)| pts[i + 1..].iter().map(move |q| [p[1] - q[1], q[0] - p[0]]));
        ![[1.0, 0.0], [0.0, 1.0]].into_iter().chain(sides).filter(|n| n[0].hypot(n[1]) > 1e-9).any(apart)
    }
}

/// What the picks say of a value: the one text they share, or None and what
/// each says, for the empty box.
fn say(v: &SharedValueDto) -> (Option<String>, String) {
    match v.texts.as_slice() {
        [(one, _)] => (Some(one.clone()), String::new()),
        l => {
            let some: Vec<String> = l.iter().take(3).map(|(t, n)| format!("{t} ({n})")).collect();
            (None, format!("{}{}", some.join(", "), if l.len() > 3 { ", …" } else { "" }))
        }
    }
}

/// What is picked, over the model: one line, so it hides little.
#[component]
pub fn SeveralBar(drawn: DrawnDto, picks: Vec<String>, adding: bool, editing: bool, on_picks: EventHandler<Vec<String>>, on_edit: EventHandler<()>, on_close: EventHandler<()>) -> Element {
    let l = kinds(&drawn, &picks);
    let n = picks.len();
    rsx! {
        div { class: "dk-follow sv", role: "group", "aria-label": "Several picked",
            div { class: "what", "aria-live": "polite",
                if n > 1 { b { {called(&drawn, &picks)} } } else { span { "Click each one, or drag a box round them" } }
            }
            if l.len() > 1 {
                for (k, ids) in l {
                    button { key: "{k}", class: "kind", title: "Keep only the {k.to_lowercase()}", onclick: move |_| on_picks.call(ids.clone()), {counted(ids.len(), &k)} }
                }
            }
            if n > 1 && !editing {
                button { class: "make", title: "Change what they share", onclick: move |_| on_edit.call(()), "Edit" }
            }
            button { "aria-label": if adding { "Done picking several" } else { "Let go of all" }, title: "Let go of all (Esc)", onclick: move |_| on_close.call(()), "✕" }
        }
    }
}

/// What several things share, each a box that changes it for all of them.
#[component]
pub fn SeveralPanel(
    project: String,
    drawn: DrawnDto,
    picks: Vec<String>,
    pulled: Option<ses_ui::Doc<DrawingDto>>,
    on_picks: EventHandler<Vec<String>>,
    on_run: EventHandler<&'static str>,
    /// The model changed; what there is to say of it.
    on_changed: EventHandler<Vec<String>>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let revision = drawn.revision;
    // Pulled shapes have no values: they are changed by pulling.
    let things: Vec<String> = picks.iter().filter(|p| !p.starts_with("piece-")).cloned().collect();
    let shared = {
        let (api, project, things) = (api.clone(), project.clone(), things.clone());
        use_resource(use_reactive!(|(project, things, revision)| {
            let api = api.clone();
            let _ = revision;
            async move {
                let Ok(pid) = project.parse::<NodeRef>() else { return Ok(SeveralDto::default()) };
                if things.is_empty() { return Ok(SeveralDto::default()) }
                client::several(&api, pid, &Several { things }).await.map_err(|e| e.message)
            }
        }))
    };
    let (s, wrong) = match &*shared.read() {
        Some(Ok(s)) => (s.clone(), None),
        Some(Err(why)) => (SeveralDto::default(), Some(why.clone())),
        None => (SeveralDto::default(), None),
    };
    let edit = {
        let (api, project, things) = (api.clone(), project.clone(), things.clone());
        use_callback(move |change: SeveralChange| {
            let Ok(pid) = project.parse::<NodeRef>() else { return };
            let (api, things) = (api.clone(), things.clone());
            action.run(async move {
                let d = client::edit_several(&api, pid, &EditSeveral { revision, things, change }).await?;
                on_changed.call(d.notes);
                Ok(())
            });
        })
    };
    let joins: Vec<_> = picks.iter().filter_map(|p| subject(&drawn, p)).collect();
    let ids: Vec<String> = joins.iter().map(|j| j.id.clone()).collect();
    let set_system = {
        let (api, project, ids) = (api.clone(), project.clone(), ids.clone());
        use_callback(move |(function, on): (SystemFunction, bool)| {
            let Ok(pid) = project.parse::<NodeRef>() else { return };
            let (api, things) = (api.clone(), ids.clone());
            action.run(async move {
                saved(pulled).await?;
                let d = client::set_system(&api, pid, &SetSystemRequest { revision, things, function, on }).await?;
                on_changed.call(d.notes);
                Ok(())
            });
        })
    };
    let put_in = {
        let ids = ids.clone();
        use_callback(move |into: String| {
            let Ok(pid) = project.parse::<NodeRef>() else { return };
            let (api, things) = (api.clone(), ids.clone());
            action.run(async move {
                saved(pulled).await?;
                let d = client::move_into_assembly(&api, pid, &MoveIntoAssembly { revision, things, into: (!into.is_empty()).then_some(into) }).await?;
                on_changed.call(d.notes);
                Ok(())
            });
        })
    };
    let choice = |proto: &str, name: &str| ses_ui::Choice {
        id: proto.into(),
        label: name.into(),
        about: proto.into(),
        group: if proto.starts_with("generic/") { "Generic (a plain box)".into() } else { "From the library".into() },
    };
    let mixed = s.made_from.len() > 1;
    let mut types: Vec<ses_ui::Choice> = Vec::new();
    if mixed {
        types.push(ses_ui::Choice { id: String::new(), label: format!("{} different types", s.made_from.len()), about: "Pick one for all of them".into(), group: String::new() });
    }
    // Of several types, only one that suits them all can be picked.
    types.extend(s.made_from.iter().filter(|m| !mixed || s.alternatives.iter().any(|a| a.proto == m.0)).map(|m| choice(&m.0, &m.1)));
    let mut others: Vec<&DetailOfferDto> = s.alternatives.iter().filter(|a| s.made_from.iter().all(|m| m.0 != a.proto)).collect();
    others.sort_by_key(|a| (!a.proto.starts_with("generic/"), a.name.clone()));
    types.extend(others.into_iter().map(|a| choice(&a.proto, &a.name)));
    let made = if mixed { String::new() } else { s.made_from.first().map(|m| m.0.clone()).unwrap_or_default() };
    // A formula follows the other values, so there is nothing to type.
    let values: Vec<SharedValueDto> = s.values.iter().filter(|v| v.texts.iter().all(|t| !t.0.trim_start().starts_with('='))).cloned().collect();
    let all: BTreeSet<String> = s.things.iter().cloned().collect();
    let inside: Vec<&DrawnThingDto> = drawn.things.iter().filter(|t| all.contains(&t.id)).collect();
    let verified = inside.iter().filter(|t| t.verified.is_some()).count();
    let unchecked = inside.iter().filter(|t| t.proposed.as_deref() == Some("unchecked")).count();
    // Not into one of themselves, or into what is in one of them.
    let homes: Vec<&DrawnAssemblyDto> = drawn
        .assemblies
        .iter()
        .filter(|a| !std::iter::successors(Some(a.id.clone()), |i| drawn.assemblies.iter().find(|x| x.id == *i)?.part_of.clone()).take(drawn.assemblies.len() + 1).any(|i| picks.contains(&i)))
        .collect();
    let home = joins.first().map(|j| j.part_of.clone()).filter(|h| joins.iter().all(|j| j.part_of == *h));
    rsx! {
        div { class: "dw3-part picked",
            if let Some(why) = &wrong {
                div { class: "dw3-flag", "{why}" }
            }
            if types.len() > usize::from(mixed) && s.plain == 0 {
                div { class: "dw3-row",
                    span { title: "What they are made from", "Made from" }
                    ses_ui::EngineerInput { compact: true, disabled: action.busy(), choice: made.clone(), choices: types,
                        on_choice: move |id: String| if !id.is_empty() && id != made { edit.call(SeveralChange::Type(id)) }
                    }
                }
            }
            for v in values.iter().cloned() {
                {
                    let (text, each) = say(&v);
                    let (name, reset, now) = (v.name.clone(), v.name.clone(), text.clone());
                    rsx! {
                        div { key: "{v.name}", class: "dw3-row sv-row",
                            span { class: if v.here > 0 { "dw3-changed" } else { "" }, title: if v.here > 0 { "Changed from its type in {v.here} of them" } else { "" }, {v.name.replace('_', " ")} }
                            ses_ui::EngineerInput { compact: true, live: false, disabled: action.busy(), placeholder: each.clone(), text: text.clone().unwrap_or_default(),
                                on_text: move |t: String| {
                                    let t = t.trim().to_string();
                                    // Left empty where they differ: nothing was said.
                                    if (t.is_empty() && now.is_none()) || now.as_ref() == Some(&t) { return }
                                    edit.call(SeveralChange::Values(vec![(name.clone(), (!t.is_empty()).then_some(t))]));
                                }
                            }
                            if v.here > 0 {
                                button { class: "dw-chip", disabled: action.busy(), "aria-label": "Use the type's {v.name} again", title: "Use the type's again", onclick: move |_| edit.call(SeveralChange::Values(vec![(reset.clone(), None)])), "↺" }
                            }
                        }
                    }
                }
            }
            if values.iter().any(|v| v.number) {
                p { class: "dw3-note", "What you type goes to all of them. Start with + or - to change each by that much: +6\"" }
            } else if !s.things.is_empty() && values.is_empty() {
                p { class: "dw3-note", "They have no sizes in common. Keep one kind of them, above the model, to change its sizes." }
            }
            if s.plain > 0 {
                p { class: "dw3-note", "{s.plain} of them are plain shapes with no type." }
            }
            if things.len() < picks.len() {
                p { class: "dw3-note", "Shapes you pulled keep their own sizes: pull their faces to change them." }
            }
        }
        if !joins.is_empty() {
            div { class: "dw3-part",
                div { class: "dw3-head", strong { "Systems" } }
                div { class: "dw3-pick",
                    for f in drawn.systems.iter().cloned() {
                        {
                            let n = joins.iter().filter(|j| j.systems.contains(&f.id)).count();
                            let on = n == joins.len();
                            rsx! {
                                button { key: "{f.id.id()}", class: if on { "dw-chip on" } else { "dw-chip" }, disabled: action.busy(), title: "{f.about}",
                                    "aria-pressed": if on { "true" } else if n > 0 { "mixed" } else { "false" },
                                    onclick: move |_| set_system.call((f.id.clone(), !on)),
                                    if on { "✓ {f.name}" } else if n > 0 { "{f.name} ({n} of {joins.len()})" } else { "{f.name}" }
                                }
                            }
                        }
                    }
                }
                if !homes.is_empty() {
                    label { class: "dw3-row", style: "align-items: center; margin-top: 8px",
                        span { "Part of" }
                        select { style: "min-width: 0; height: 32px", disabled: action.busy(), onchange: move |e| if e.value() != "?" { put_in.call(e.value()) },
                            if home.is_none() { option { value: "?", selected: true, "Not all the same" } }
                            option { value: "", selected: home == Some(None), "No assembly" }
                            for a in homes {
                                option { key: "{a.id}", value: "{a.id}", selected: home.as_ref().is_some_and(|h| h.as_deref() == Some(a.id.as_str())), "{a.name}" }
                            }
                        }
                    }
                }
            }
        }
        if !inside.is_empty() {
            div { class: "dw3-part",
                div { class: "dw3-head", strong { "{verified} of {inside.len()} verified" } }
                div { class: "dw3-pick",
                    if verified < inside.len() { button { class: "dw-chip", disabled: action.busy(), onclick: move |_| on_run.call("VE"), "Verify all" } }
                    if verified > 0 { button { class: "dw-chip", disabled: action.busy(), onclick: move |_| on_run.call("TB"), "Take it back" } }
                    if unchecked > 0 {
                        button { class: "dw-chip", disabled: action.busy(), title: "What was proposed from the PDF is there", onclick: move |_| on_run.call("YE"), "Right ({unchecked})" }
                        button { class: "dw-chip", disabled: action.busy(), title: "What was proposed from the PDF is not there: take it out", onclick: move |_| on_run.call("NO"), "Not there ({unchecked})" }
                    }
                }
            }
        }
        {action.error()}
        details {
            summary { "What is picked ({picks.len()})" }
            for id in picks.iter().cloned() {
                {
                    let left = toggled(picks.clone(), &id);
                    rsx! {
                        button { key: "{id}", class: "dk-row", title: "Let go of this one", onclick: move |_| on_picks.call(left.clone()), span { {name_of(&drawn, &id)} } i { "✕" } }
                    }
                }
            }
        }
    }
}

/// The things and shapes the picks come to, with what is in each assembly.
pub fn opened(d: &DrawnDto, picks: &[String]) -> Vec<String> {
    joined(Vec::new(), picks.iter().flat_map(|p| if d.assemblies.iter().any(|a| a.id == *p) { within(d, p) } else { vec![p.clone()] }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nest::tests::thing;

    fn ids(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    fn model() -> DrawnDto {
        let piece = |id: &str, name: &str| DrawnPieceDto { id: id.into(), name: name.into(), systems: vec![], part_of: None, on: None };
        DrawnDto {
            things: vec![
                thing("W1", "wall", "wall/wood-2x6-16"),
                thing("W2", "wall", "wall/wood-2x6-16"),
                thing("W3", "wall", "wall/wood-2x4-16"),
                thing("B1", "system/beam", "generic/beam"),
                thing("D1", "filler/door", "opening/door-3068"),
                thing("C1", "connection/holdown", "detail/holdown"),
            ],
            pieces: vec![piece("piece-1", "W10x22"), piece("piece-2", "W10x22"), piece("piece-3", "W12x26")],
            assemblies: vec![DrawnAssemblyDto { id: "porch".into(), name: "Porch".into(), part_of: None }],
            ..DrawnDto::default()
        }
    }

    #[test]
    fn picks_go_in_and_out_and_a_range_runs_either_way() {
        assert_eq!(toggled(ids(&["a", "b"]), "a"), ["b"]);
        assert_eq!(toggled(ids(&["b"]), "a"), ["b", "a"]);
        assert_eq!(joined(ids(&["a", "b"]), ids(&["b", "c"])), ["a", "b", "c"]);
        let rows = ids(&["a", "b", "c", "d"]);
        assert_eq!(between(&rows, "b", "d"), ["b", "c", "d"]);
        assert_eq!(between(&rows, "c", "a"), ["c", "b", "a"]);
        assert_eq!(between(&rows, "gone", "a"), ["a"]);
    }

    #[test]
    fn they_are_counted_by_what_they_are() {
        let d = model();
        assert_eq!(called(&d, &ids(&["W1", "W3"])), "2 walls");
        assert_eq!(called(&d, &ids(&["W1", "B1", "piece-1"])), "3 picked");
        assert_eq!(kinds(&d, &ids(&["B1", "W1", "porch", "W2"])), [("Beams".to_string(), ids(&["B1"])), ("Walls".into(), ids(&["W1", "W2"])), ("Assemblies".into(), ids(&["porch"]))]);
        assert_eq!([counted(1, "Floors"), counted(1, "Assemblies"), counted(2, "Floors"), counted(1, "Built part by part")], ["1 floor", "1 assembly", "2 floors", "1 built part by part"]);
        assert_eq!(still(&d, &ids(&["W1", "gone", "porch"])), ["W1", "porch"]);
    }

    #[test]
    fn all_like_it_are_made_from_the_same() {
        let d = model();
        assert_eq!(like(&d, &ids(&["W2"])), ["W2", "W1"]);
        assert_eq!(like(&d, &ids(&["W3", "piece-2"])), ["W3", "piece-2", "piece-1"]);
    }

    #[test]
    fn a_box_picks_the_level_that_is_open() {
        let d = model();
        assert_eq!(boxable(&d, Some(Tree::Assemblies)), ["W1", "W2", "W3"]);
        assert_eq!(boxable(&d, Some(Tree::Members)), ["B1", "D1", "piece-1", "piece-2", "piece-3"]);
        assert_eq!(boxable(&d, None), ["W1", "W2", "W3", "B1", "piece-1", "piece-2", "piece-3"]);
    }

    #[test]
    fn to_the_right_takes_what_is_inside_and_to_the_left_what_it_touches() {
        let right = Dragged::read("[10, 10, 110, 60]").unwrap();
        let left = Dragged::read("[110, 60, 10, 10]").unwrap();
        assert_eq!((right.touching, left.touching, left.lo, left.hi), (false, true, right.lo, right.hi));
        let inside = [20.0, 20.0, 40.0, 20.0, 40.0, 40.0];
        let across = [0.0, 30.0, 200.0, 30.0, 200.0, 32.0];
        // Its square overlaps the box's corner; the thing itself does not.
        let slanted = [104.0, 0.0, 164.0, 60.0, 166.0, 58.0];
        let away = [200.0, 200.0, 210.0, 200.0, 210.0, 210.0];
        assert_eq!([&inside, &across, &slanted, &away].map(|p| right.takes(p)), [true, false, false, false]);
        assert_eq!([&inside, &across, &slanted, &away].map(|p| left.takes(p)), [true, true, false, false]);
        assert!(!left.takes(&[]), "behind the eye");
    }

    #[test]
    fn a_things_box_is_turned_with_it_and_holds_what_is_in_it() {
        use glam::DQuat;
        use ses_view::{Frame, LVec3};
        use ses_units::Length;
        let part = |half: [i64; 3]| ses_view::Piece::add(ses_view::Prim::Box { half: half.map(Length::inches) }, Frame::default());
        let node = |key: &str, parent, rot, at: [i64; 3], pieces| ses_view::Node {
            key: key.into(), label: key.into(), level: Default::default(), tone: Default::default(), parent, pieces,
            frame: Frame::new(rot, LVec3::new(Length::inches(at[0]), Length::inches(at[1]), Length::inches(at[2]))),
        };
        let turned = DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2);
        let s = ses_view::Scene {
            nodes: vec![
                node("model", None, DQuat::IDENTITY, [0; 3], vec![part([500, 500, 1])]),
                node("wall", Some(0), turned, [100, 0, 0], vec![part([50, 3, 48])]),
                node("stud", Some(1), turned, [100, 60, 0], vec![part([2, 2, 48])]),
                node("other", Some(0), DQuat::IDENTITY, [900, 0, 0], vec![part([1, 1, 1])]),
            ],
            ..Default::default()
        };
        let c = corners(&s, "wall").unwrap();
        assert_eq!(c.len(), 24);
        let span = |a: usize| c.iter().skip(a).step_by(3).fold((f64::INFINITY, f64::NEG_INFINITY), |s, v| (s.0.min(*v), s.1.max(*v)));
        let near = |s: (f64, f64), lo: f64, hi: f64| (s.0 - lo).abs() < 0.01 && (s.1 - hi).abs() < 0.01;
        assert!(near(span(0), 97.0, 103.0) && near(span(1), -50.0, 62.0) && near(span(2), -48.0, 48.0), "{c:?}");
        assert!(corners(&s, "gone").is_none());
    }

    #[test]
    fn what_they_share_is_shown_and_what_differs_is_told() {
        let v = |t: &[(&str, usize)]| SharedValueDto { name: "height".into(), texts: t.iter().map(|x| (x.0.to_string(), x.1)).collect(), here: 0, number: true };
        assert_eq!(say(&v(&[("9'", 3)])), (Some("9'".into()), String::new()));
        assert_eq!(say(&v(&[("9'", 2), ("10'", 1)])), (None, "9' (2), 10' (1)".into()));
    }
}
