//! The right side of the review (ADR 0081): the properties the graph needs
//! from what is selected on the drawing, each with where it came from, and
//! a short list of what is left to check. Accepting and discarding happen
//! on the drawing; the panel says what the find is.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Badge, Button, Choice, Tone};
use suite_draft::scan::assembly::{self, Filled};
use suite_draft::scan::fields::{self, Source};
use suite_draft::scan::{FindDto, FindPick, KindChoice, Roles, Status};

/// The source mark beside a value, and what it means.
fn mark(s: &Source) -> (&'static str, String) {
    let why = match s {
        Source::Typed => "You typed this.".to_string(),
        Source::Read => "Read off the drawings.".to_string(),
        Source::Note(n) => format!("From {n}"),
        Source::Conflict(o) => format!("The sheets disagree. The architect's value is used; the other said {o}. Type a value to settle it."),
        Source::Assumed => "Nothing on the drawings said: the office default.".to_string(),
        Source::Missing => "Nothing on the drawings said, and there is no default.".to_string(),
    };
    (s.word(), why)
}

/// What is selected: its kind, roles and values.
#[component]
#[allow(clippy::too_many_arguments)]
pub fn PropsPanel(
    sel: Vec<(FindDto, FindPick)>,
    kinds: Vec<KindChoice>,
    can_edit: bool,
    /// One wall selected: its roles as the proposal sees them, and why.
    roles: Option<(Roles, String)>,
    learned: Option<suite_draft::learn::LearnedFind>,
    on_status: EventHandler<Status>,
    on_kind: EventHandler<String>,
    on_roles: EventHandler<Option<Roles>>,
    on_value: EventHandler<(String, Option<f64>)>,
    /// The marks (or sizes, or products) already in the set.
    words: Vec<String>,
    on_word: EventHandler<(String, String)>,
    /// What fills the floor or roof picked (ADR 0201).
    #[props(default)]
    made: Option<Filled>,
) -> Element {
    if sel.is_empty() {
        return rsx! {
            div { class: "sc-props muted",
                p { "Click a wall, outline, opening or framing bay on the drawing to see what the graph needs from it." }
                p { "Accept with ✓ or A, discard with ✕ or D. Shift+A accepts a wall with its doors and windows. Tab goes to the next one to check, least sure first. Drag a box on an empty part of the drawing to take in several." }
            }
        };
    }
    let (f0, p0) = sel[0].clone();
    let many = sel.len() > 1;
    // One kind for all, or the panel only offers accept and discard.
    let same = sel.iter().all(|(_, p)| std::ptr::eq(fields::fields_for(&p.kind), fields::fields_for(&p0.kind)));
    let st = if sel.iter().all(|(_, p)| p.status == p0.status) { Some(p0.status) } else { None };
    let mut choices: Vec<Choice> = kinds.iter().map(|k| Choice::new(k.path.clone(), k.name.clone())).collect();
    if !choices.iter().any(|c| c.id == p0.kind) {
        choices.insert(0, Choice::new(p0.kind.clone(), p0.kind.clone()));
    }
    let title = if many {
        format!("{} selected", sel.len())
    } else {
        format!("{}: {}", f0.key, p0.kind)
    };
    let sure = (f0.confidence * 100.0).round() as i64;
    let is_wall = !many && matches!(p0.kind.as_str(), "wall" | "support/stem-wall") && p0.status != Status::Rejected;
    let (now, roles_why) = roles.clone().unwrap_or_default();
    let said = p0.roles.is_some();
    let rows: Vec<(fields::Field, Option<f64>, Source)> = if same {
        fields::fields_for(&p0.kind)
            .iter()
            .map(|fd| {
                let vals: Vec<(Option<f64>, Source)> = sel.iter().map(|(f, p)| fields::value_of(fd, f, Some(p), None)).collect();
                let v = fields::shared(&vals.iter().map(|x| x.0).collect::<Vec<_>>());
                let src = if vals.iter().all(|x| x.1 == vals[0].1) { vals[0].1.clone() } else { Source::Read };
                // What was worked out for it, over the office's usual.
                let own = made.as_ref().filter(|_| !many && matches!(src, Source::Assumed | Source::Missing)).and_then(|m| match fd.key {
                    "spacing_in" => m.spacing_in,
                    "depth_in" => m.depth_in,
                    _ => None,
                });
                if own.is_some() {
                    return (*fd, own, Source::Assumed);
                }
                (*fd, v.or(if many { None } else { vals[0].0 }), src)
            })
            .collect()
    } else {
        Vec::new()
    };
    let moved = !many && (p0.moved.is_some() || p0.value("pieces").is_some());
    let changed = !many && p0.kind != f0.proposed;
    rsx! {
        div { class: "sc-props",
            div { class: "sc-props-head",
                b { "{title}" }
                if !many { Badge { text: format!("{sure}% sure"), tone: if f0.confidence >= 0.8 { Tone::Ok } else if f0.confidence >= 0.6 { Tone::Info } else { Tone::Warn } } }
                match st {
                    Some(Status::Confirmed) => rsx! { Badge { text: "accepted".to_string(), tone: Tone::Ok } },
                    Some(Status::Rejected) => rsx! { Badge { text: "discarded".to_string(), tone: Tone::Bad } },
                    Some(Status::Unchecked) => rsx! { Badge { text: "to check".to_string(), tone: Tone::Info } },
                    None => rsx! {},
                }
            }
            if can_edit {
                div { class: "sc-props-acts",
                    if st != Some(Status::Confirmed) { Button { small: true, primary: true, onclick: move |_| on_status.call(Status::Confirmed), "✓ Accept" } }
                    if st != Some(Status::Rejected) { Button { small: true, onclick: move |_| on_status.call(Status::Rejected), "✕ Discard" } }
                    if st != Some(Status::Unchecked) { Button { small: true, onclick: move |_| on_status.call(Status::Unchecked), "Undo" } }
                }
            }
            if same && can_edit {
                ses_ui::EngineerInput { key: "{f0.id}-kind", label: "What it is".to_string(), choice: Some(p0.kind.clone()), choices,
                    summary: "The library kind it is built as. Changing it accepts it.".to_string(),
                    on_choice: move |k: String| on_kind.call(k) }
            }
            if is_wall {
                div { class: "sc-roles",
                    label { title: "Carries floors or roof down to the foundation",
                        input { r#type: "checkbox", disabled: !can_edit, checked: now.bearing,
                            onchange: move |e: FormEvent| on_roles.call(Some(Roles { bearing: e.checked(), shear: now.shear })) }
                        "Bearing"
                    }
                    label { title: "Resists wind and earthquake along its length (a shear wall)",
                        input { r#type: "checkbox", disabled: !can_edit, checked: now.shear,
                            onchange: move |e: FormEvent| on_roles.call(Some(Roles { bearing: now.bearing, shear: e.checked() })) }
                        "Shear"
                    }
                    label { title: "A partition: neither bearing nor shear. Unticking it goes back to the reader's guess.",
                        input { r#type: "checkbox", disabled: !can_edit, checked: !now.structural(),
                            onchange: move |e: FormEvent| on_roles.call(if e.checked() { Some(Roles::NONE) } else { None }) }
                        "Non-structural"
                    }
                    span { class: "muted", if said { "Your choice." } else { "Guess: {roles_why}" } }
                }
            }
            // Its mark, size or product (ADR 0173): what a misread is put
            // right by, and what the sheets and checks go by.
            if let Some(w) = fields::words_for(&p0.kind).filter(|_| same) {
                {
                    let of = |f: &FindDto, p: &FindPick| p.value(w.key).or_else(|| f.prop(w.key)).unwrap_or("").to_string();
                    let now = of(&f0, &p0);
                    let one = sel.iter().all(|(f, p)| of(f, p) == now);
                    let typed = p0.value(w.key).is_some();
                    let read = f0.prop(w.key).unwrap_or("nothing").to_string();
                    let (word, why) = if typed { ("typed", format!("You typed this. It was read as {read}. Clear it to go back.")) } else if !now.is_empty() && f0.prop("added") == Some("true") { ("typed", "You typed this when you added it.".to_string()) } else if now.is_empty() { ("missing", "Nothing was read. Type it here.".to_string()) } else { ("read", "Read off the drawings.".to_string()) };
                    rsx! {
                        div { class: "sc-prop",
                            ses_ui::EngineerInput { key: "{f0.id}-{w.key}-{sel.len()}", label: w.label.to_string(), text: if one { now } else { String::new() }, live: false,
                                placeholder: if one { String::new() } else { "several".to_string() },
                                summary: w.about.to_string(), list: "sc-words".to_string(), locked: (!can_edit).then(|| "Read only.".to_string()),
                                on_text: move |t: String| on_word.call((w.key.to_string(), t)) }
                            span { class: "sc-src {word}", title: "{why}", "{word}" }
                        }
                        datalist { id: "sc-words", for w in words { option { key: "{w}", value: "{w}" } } }
                    }
                }
            }
            // What a floor or a roof is made of, and which way it goes.
            if same && !fields::made_of(&p0.kind).is_empty() {
                {
                    let all = fields::made_of(&p0.kind);
                    let one = |id: &str, label: &str| Choice::new(id.to_string(), label.to_string());
                    let theirs = made.as_ref().and_then(|m| all.iter().find(|(id, _)| *id == m.proto)).map_or("As the set shows it".to_string(), |(_, l)| format!("{l} (worked out)"));
                    let mut of = vec![one("", &theirs)];
                    of.extend(all.iter().map(|(id, l)| one(id, l)));
                    let runs = made.as_ref().filter(|m| m.spacing_in.is_some());
                    let way = |x: bool| if x { "Left to right" } else { "Up and down" };
                    let mut ways = vec![one("", &runs.map_or(String::new(), |m| format!("{} (worked out)", way(m.run_x))))];
                    ways.extend([one("x", way(true)), one("y", way(false))]);
                    rsx! {
                        ses_ui::EngineerInput { key: "{f0.id}-made", label: "Made of".to_string(), choice: Some(p0.value(fields::MADE_OF).unwrap_or("").to_string()), choices: of,
                            locked: (!can_edit).then(|| "Read only.".to_string()),
                            summary: "Its members are laid out from this, here and in the 3D model.".to_string(),
                            on_choice: move |k: String| on_word.call((fields::MADE_OF.to_string(), k)) }
                        if runs.is_some() {
                            ses_ui::EngineerInput { key: "{f0.id}-run", label: "Members run".to_string(), choice: Some(p0.value(assembly::RUN).unwrap_or("").to_string()), choices: ways,
                                locked: (!can_edit).then(|| "Read only.".to_string()),
                                summary: "Which way on the plan the joists, trusses or rafters go.".to_string(),
                                on_choice: move |k: String| on_word.call((assembly::RUN.to_string(), k)) }
                        }
                        if let Some(m) = &made { p { class: "sc-why", "{m.why}" } }
                    }
                }
            }
            for (fd, v, src) in rows {
                {
                    let (word, why) = mark(&src);
                    let key = fd.key;
                    rsx! {
                        div { key: "{key}", class: "sc-prop",
                            ses_ui::EngineerInput { key: "{f0.id}-{key}-{sel.len()}", label: fd.label.to_string(), unit: fd.unit.to_string(), value: v, live: false,
                                optional: true,
                                summary: fd.about.to_string(),
                                locked: if fd.from_shape { Some("Measured on the drawing: drag it to change.".to_string()) } else if !can_edit { Some("Read only.".to_string()) } else { None },
                                on_value: move |v: Option<f64>| on_value.call((key.to_string(), v)) }
                            span { class: "sc-src {word}", title: "{why}", "{word}" }
                        }
                    }
                }
            }
            // What the notes say that is not a number (framing, sheathing,
            // material, a header size), with which note.
            if !many {
                for (k, v, from) in f0.props.iter().filter(|(k, _)| !k.ends_with(".from") && !fields::fields_for(&p0.kind).iter().any(|fd| fd.key == k.as_str())).filter_map(|(k, v)| f0.prop(&format!("{k}.from")).map(|fr| (k.clone(), v.clone(), fr.to_string()))) {
                    div { key: "w{k}", class: "sc-prop",
                        span { class: "sc-noteval", b { "{word_of(&k)}: " } "{v}" }
                        span { class: "sc-src note", title: "From {from}", "note" }
                    }
                }
            }
            if !many {
                p { class: "sc-why",
                    if moved { b { "You moved it. " } }
                    "{f0.why}"
                    if changed { " Read as {f0.proposed}; you changed it." }
                }
                if let Some(l) = learned {
                    crate::learn::LearnLine { find: l }
                }
            }
        }
    }
}

fn word_of(key: &str) -> &str {
    match key {
        "framing" => "Framing",
        "sheathing" => "Sheathing",
        "material" => "Material",
        "header" => "Header",
        k => k,
    }
}

/// What the set's notes and the labels on its plans say things are built
/// of (ADR 0082): accept or discard each, and see what it covers.
#[component]
pub fn NotesList(
    notes: Vec<(suite_draft::scan::notes::NoteDto, Status, usize)>,
    read: usize,
    can_edit: bool,
    on_status: EventHandler<(NodeRef, Status)>,
    on_show: EventHandler<NodeRef>,
) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        div { class: "sc-left-list",
            div { class: "sc-only sc-click", onclick: move |_| open.toggle(),
                if open() { "▾ " } else { "▸ " }
                "What the notes say ({notes.len()}, from {read} general notes and the plans' labels)"
            }
            if open() {
                if notes.is_empty() {
                    p { class: "muted sc-pad", "No note or label says what a wall, floor or roof is built of." }
                }
                for (n, st, covers) in notes {
                    {
                        let id = n.id;
                        let head = if n.number.is_empty() { format!("{} label", n.sheet) } else { format!("{} note {}", n.sheet, n.number) };
                        let vals = n.values.iter().map(|(k, v)| format!("{} {v}", word_of(k).replace('_', " "))).collect::<Vec<_>>().join(", ");
                        rsx! {
                            div { key: "{id}", class: if st == Status::Rejected { "sc-note rejected" } else { "sc-note" },
                                div { class: "sc-note-head",
                                    b { "{head}" }
                                    span { class: "muted", " {n.scope}" }
                                    span { class: "sc-grow" }
                                    if covers > 0 {
                                        button { class: "dw-chip", title: "Select what it covers on this plan", onclick: move |_| on_show.call(id), "covers {covers}" }
                                    } else {
                                        span { class: "muted", "covers none" }
                                    }
                                    if can_edit {
                                        match st {
                                            Status::Unchecked => rsx! {
                                                button { class: "dw-chip ok", title: "Accept", onclick: move |_| on_status.call((id, Status::Confirmed)), "✓" }
                                                button { class: "dw-chip no", title: "Discard: it covers nothing", onclick: move |_| on_status.call((id, Status::Rejected)), "✕" }
                                            },
                                            _ => rsx! { button { class: "dw-chip", title: "Undo", onclick: move |_| on_status.call((id, Status::Unchecked)), "↶" } },
                                        }
                                    }
                                }
                                div { class: "sc-note-vals", "{vals}" }
                                div { class: "muted sc-note-text", "{n.text}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// What is left to check on this plan, least sure first: a short list
/// under the panel, for finding the ones too small to see.
#[component]
pub fn ToCheck(left: Vec<(NodeRef, String, String, f64)>, on_pick: EventHandler<NodeRef>) -> Element {
    rsx! {
        div { class: "sc-left-list",
            div { class: "sc-only", if left.is_empty() { "Nothing left to check on this plan." } else { "{left.len()} left to check on this plan" } }
            for (id, key, kind, sure) in left {
                div { key: "{id}", class: "sc-mini", onclick: move |_| on_pick.call(id),
                    span { class: "sc-key", "{key}" }
                    span { "{kind}" }
                    span { class: "muted", "{(sure * 100.0).round()}%" }
                }
            }
        }
    }
}
