//! What is in the drawn model (ADR 0086, 0088), the library's last tab: its
//! levels, the drawing sets it can read, what is drawn so far and what the
//! picked thing is. Members are never edited here: they come from the
//! prototype's values.
//!
//! Junctions (ADR 0089) are where two drawn things' ports touch; each
//! lists the library's details that fit, and one click joins them.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{use_action, use_api};
use suite_draft::client;
use suite_draft::dto::{CheckProposedRequest, ConnectRequest, DrawnDto, JunctionQuery, MoveSheetRequest, NewLevel, ProposeRequest, SectionDto, SheetDto};

/// A length as the office writes it (9'-1 1/8").
fn feet(inches: f64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial)
        .format(ses_units::Length::from_in_f64(inches))
}

#[component]
pub fn DrawnPanel(
    project: String,
    drawn: Option<DrawnDto>,
    /// The level the window draws on.
    active: Option<String>,
    /// A level picked to draw on.
    on_level: EventHandler<String>,
    /// A level was added: reload the model and the scene.
    on_changed: EventHandler<()>,
    /// What is picked in the window (a thing's id when a drawn thing).
    #[props(default)]
    picked: String,
    /// The project's drawing sets (id, name), to propose into the model.
    #[props(default)]
    sets: Vec<(NodeRef, String)>,
    /// The sets' sheets hung in the model (ADR 0103).
    #[props(default)]
    sheets: Vec<SheetDto>,
    /// Look square at a hung sheet.
    on_look: EventHandler<SheetDto>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut name = use_signal(String::new);
    // The drawn thing whose properties show: picked in the list, or in the window.
    let mut chosen: Signal<Option<String>> = use_signal(|| None);
    let picked_thing = picked.clone();
    use_effect(use_reactive!(|picked_thing| {
        if !picked_thing.is_empty() {
            chosen.set(Some(picked_thing));
        }
    }));
    let mut elevation = use_signal(String::new);
    let revision = drawn.as_ref().map(|d| d.revision).unwrap_or(0);
    let levels = drawn.as_ref().map(|d| d.levels.clone()).unwrap_or_default();
    let tops = drawn.as_ref().map(|d| d.tops.clone()).unwrap_or_default();
    let things = drawn.as_ref().map(|d| d.things.clone()).unwrap_or_default();
    let next_name = format!("Level {}", levels.len() + 1);
    let junctions = drawn
        .as_ref()
        .map(|d| d.junctions.clone())
        .unwrap_or_default();
    let names: Vec<(String, String)> = things
        .iter()
        .map(|t| (t.id.clone(), t.name.clone()))
        .collect();
    let name_of = |id: &str| {
        names
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, n)| n.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let joined = junctions.iter().filter(|j| j.connected.is_some()).count();
    let project_id = project.clone();
    let join_api = api.clone();
    let cut_api = api.clone();
    let sheet_api = api.clone();
    let nothing_drawn = things.is_empty();
    let (can_undo, can_redo) = drawn.as_ref().map(|d| (d.undo, d.redo)).unwrap_or((0, 0));
    // Undo (back = true) or redo the last edit (ADR 0094).
    let step = {
        let api = api.clone();
        let project = project.clone();
        move |back: bool| {
            let Ok(pid) = project.parse::<NodeRef>() else { return };
            let api = api.clone();
            action.run(async move {
                if back {
                    client::undo(&api, pid).await?;
                } else {
                    client::redo(&api, pid).await?;
                }
                on_changed.call(());
                Ok(())
            });
        }
    };
    let step_key = step.clone();
    let step_undo = step.clone();
    let step_redo = step;
    let mut sheet_note: Signal<Option<String>> = use_signal(|| None);
    // What the last proposal had to say (ADR 0096).
    let mut propose_notes: Signal<Vec<String>> = use_signal(Vec::new);
    let propose_api = api.clone();
    let check_api = api.clone();
    let top_check_api = api.clone();
    let link_api = api.clone();
    let move_api = api.clone();
    // How far a sheet's nudge buttons move it, typed (inches).
    let mut nudge = use_signal(|| "12".to_string());
    // Read one PDF or several straight into the model (ADR 0103): the
    // first makes a set, the rest are read into it, then it is proposed.
    let pid_now = use_signal(|| project.clone());
    let read_api = api.clone();
    let read_files = use_callback(move |files: Vec<dioxus::html::FileData>| {
        if files.is_empty() {
            return;
        }
        let Ok(pid) = pid_now.peek().parse::<NodeRef>() else { return };
        let api = read_api.clone();
        action.run(async move {
            let mut id = None;
            for file in files {
                let fname = file.name();
                let bytes = file.read_bytes().await.map_err(|e| ses_ui::ApiError { status: 0, message: format!("Could not read {fname}: {e}") })?;
                match id {
                    None => {
                        let set = fname.trim_end_matches(".pdf").trim_end_matches(".PDF").to_string();
                        id = Some(client::create_scan_from(&api, pid, &set, &fname, bytes.to_vec(), Default::default()).await?.summary.id);
                    }
                    Some(i) => {
                        client::add_pdf(&api, i, None, &fname, bytes.to_vec(), Default::default()).await?;
                    }
                }
            }
            let Some(scan) = id else { return Ok(()) };
            let d = client::drawn_model(&api, pid).await?;
            let d = client::propose_scan(&api, pid, &ProposeRequest { revision: d.revision, scan }).await?;
            propose_notes.set(d.notes);
            on_changed.call(());
            Ok(())
        });
    });
    let unchecked = things.iter().filter(|t| t.proposed.as_deref() == Some("unchecked")).count();
    // The section shown, with the junction it was cut at.
    let mut shown: Signal<Option<(String, SectionDto)>> = use_signal(|| None);

    let add = move |_| {
        let Ok(pid) = project.parse::<NodeRef>() else {
            return;
        };
        let typed = name.peek().trim().to_string();
        let level_name = if typed.is_empty() {
            next_name.clone()
        } else {
            typed
        };
        let at = elevation.peek().trim().to_string();
        let api = api.clone();
        action.run(async move {
            let elevation_in = if at.is_empty() {
                0.0
            } else {
                ses_units::parse(&at, ses_units::System::Imperial)
                    .map_err(|e| anyhow_like(format!("Elevation \"{at}\": {e}")))?
                    .to_in_f64()
            };
            client::add_level(
                &api,
                pid,
                &NewLevel {
                    revision,
                    name: level_name,
                    elevation_in,
                },
            )
            .await?;
            name.set(String::new());
            elevation.set(String::new());
            on_changed.call(());
            Ok(())
        });
    };

    rsx! {
        div { tabindex: "0",
            onkeydown: move |e: KeyboardEvent| {
                let m = e.modifiers();
                if !(m.ctrl() || m.meta()) || action.busy() {
                    return;
                }
                match e.key() {
                    Key::Character(c) if c.eq_ignore_ascii_case("z") && m.shift() => step_key(false),
                    Key::Character(c) if c.eq_ignore_ascii_case("z") => step_key(true),
                    Key::Character(c) if c.eq_ignore_ascii_case("y") => step_key(false),
                    _ => {}
                }
            },
            div { class: "dw3-undo",
                button { class: "dw-chip", title: "Take back your last edit (Ctrl+Z)",
                    disabled: action.busy() || can_undo == 0,
                    onclick: move |_| step_undo(true),
                    "↶ Undo ({can_undo})"
                }
                button { class: "dw-chip", title: "Put back what you undid (Ctrl+Y)",
                    disabled: action.busy() || can_redo == 0,
                    onclick: move |_| step_redo(false),
                    "↷ Redo ({can_redo})"
                }
            }
            h4 { "Levels (from the drawing)" }
            if tops.is_empty() {
                p { class: "dw3-note", "Nothing drawn yet. Draw anywhere: levels are read from the tops of what you draw." }
            }
            for t in tops.iter() {
                {
                    let first = t.things.first().cloned().unwrap_or_default();
                    let on = active.as_deref() == Some(first.as_str());
                    let count = t.things.len();
                    rsx! {
                        div { key: "{t.name}{t.elevation_in}", class: if on { "dw3-part picked" } else { "dw3-part" },
                            div { class: "dw3-head",
                                span { strong { "{feet(t.elevation_in)}" } " · {t.name}" }
                                button { class: if on { "dw-chip on" } else { "dw-chip" },
                                    title: "Draw on top of it: the window's grid sits on this top ({count} things)",
                                    disabled: first.is_empty(),
                                    onclick: move |_| on_level.call(first.clone()),
                                    if on { "Drawing here" } else { "Draw on top" }
                                }
                            }
                        }
                    }
                }
            }
            h4 { "Reference planes" }
            p { class: "dw3-note", "Optional named heights (an architect's T.O. plate). Things are not tied to them unless you draw on one. Page Up / Page Down moves a free grid up or down one step." }
            for l in levels.iter() {
                {
                    let id = l.id.clone();
                    let on = active.as_deref() == Some(l.id.as_str());
                    rsx! {
                        div { key: "{l.id}", class: if on { "dw3-part picked" } else { "dw3-part" },
                            div { class: "dw3-head",
                                span { strong { "{l.name}" } " · {feet(l.elevation_in)}" }
                                button { class: if on { "dw-chip on" } else { "dw-chip" },
                                    title: "Draw on this reference plane: the window's grid sits on its top",
                                    onclick: move |_| on_level.call(id.clone()),
                                    if on { "Drawing here" } else { "Draw here" }
                                }
                            }
                        }
                    }
                }
            }
            div { class: "dw3-row",
                span { "Name" }
                ses_ui::EngineerInput { compact: true, placeholder: "Level {levels.len() + 1}", text: name(), on_text: move |t: String| name.set(t) }
            }
            div { class: "dw3-row",
                span { "Elevation" }
                ses_ui::EngineerInput { compact: true, placeholder: "0, or 9'-1 1/8\"", text: elevation(), on_text: move |t: String| elevation.set(t) }
            }
            button { class: "dw-chip", disabled: action.busy(), onclick: add, "+ Add reference plane" }
            {action.error()}

            h4 { "From drawing sets" }
            div { class: "dw3-undo",
                label { class: "dw-chip sc-add",
                    title: "Read a PDF set (or several PDFs of one set: plans, elevations, a structural set) and propose its walls and floors into this model. Its sheets hang in the model where they belong.",
                    "Read a PDF set here"
                    input { r#type: "file", accept: ".pdf", multiple: true, style: "display:none", onchange: move |e| read_files.call(e.files()) }
                }
                if action.busy() { span { class: "dw3-note", "Reading…" } }
            }
            for (sid, sname) in sets.iter().cloned() {
                div { key: "{sid}", class: "dw3-row",
                    span { class: "dw3-note", "{sname}" }
                    button { class: "dw-chip",
                        title: "Draw each wall and floor read from this set with the nearest prototype in the library, pale until you check it. Proposing again keeps what is there and takes out what was rejected.",
                        disabled: action.busy(),
                        onclick: {
                            let api = propose_api.clone();
                            let project = project_id.clone();
                            move |_| {
                                let Ok(pid) = project.parse::<NodeRef>() else { return };
                                let api = api.clone();
                                action.run(async move {
                                    let d = client::propose_scan(&api, pid, &ProposeRequest { revision, scan: sid }).await?;
                                    propose_notes.set(d.notes);
                                    on_changed.call(());
                                    Ok(())
                                });
                            }
                        },
                        "Propose into the model"
                    }
                }
            }
            for n in propose_notes() {
                div { class: "dw3-note", "{n}" }
            }
            if unchecked > 0 {
                p { class: "dw3-note", "{unchecked} proposed things to check: ✓ if right, ✗ if not there." }
            }
            if !sheets.is_empty() {
                h4 { "Sheets in the model" }
                p { class: "dw3-note", "Each sheet hangs where it belongs: a plan on its level, an elevation on the plan edge it looks at. Nudge one if it sits off; it stays relative to what it hangs from." }
                div { class: "dw3-row",
                    span { class: "dw3-note", "Nudge by (in)" }
                    input { class: "dw3-in", value: "{nudge}", oninput: move |e| nudge.set(e.value()) }
                }
            }
            for sh in sheets.iter().cloned() {
                div { key: "{sh.id}", class: "dw3-row",
                    span { class: "dw3-note", "{sh.title}" }
                    button { class: "dw-chip", title: "Look square at this sheet; the work plane goes onto it",
                        onclick: {
                            let sh = sh.clone();
                            move |_| on_look.call(sh.clone())
                        },
                        "Look"
                    }
                    for (label, by, tip) in [("←", [-1.0, 0.0], "Nudge left (along)"), ("→", [1.0, 0.0], "Nudge right (along)"), ("↑", [0.0, 1.0], "Nudge up (plan: across)"), ("↓", [0.0, -1.0], "Nudge down (plan: across)")] {
                        button { class: "dw-chip", title: tip,
                            disabled: action.busy(),
                            onclick: {
                                let api = move_api.clone();
                                let project = project_id.clone();
                                let id = sh.id.clone();
                                move |_| {
                                    let Ok(pid) = project.parse::<NodeRef>() else { return };
                                    let Ok(d) = nudge.peek().trim().trim_end_matches('"').parse::<f64>() else { return };
                                    let api = api.clone();
                                    let sheet = id.clone();
                                    action.run(async move {
                                        client::move_sheet(&api, pid, &MoveSheetRequest { revision, sheet, by_in: [by[0] * d, by[1] * d] }).await?;
                                        on_changed.call(());
                                        Ok(())
                                    });
                                }
                            },
                            "{label}"
                        }
                    }
                }
            }

            h4 { "Drawn" }
            if things.is_empty() {
                p { class: "dw3-note", "Nothing drawn yet." }
            }
            // A proposed thing picked in the window is checked right here,
            // where it is seen in place (ADR 0103).
            if let Some(t) = chosen().and_then(|c| things.iter().find(|t| t.id == c && t.proposed.as_deref() == Some("unchecked")).cloned()) {
                div { class: "dw3-row",
                    span { class: "dw3-flag", "Proposed from {t.proposed_from.clone().unwrap_or_default()}: is it right?" }
                    for (right, label) in [(true, "✓ Right"), (false, "✗ Not there")] {
                        button { class: "dw-chip",
                            disabled: action.busy(),
                            onclick: {
                                let api = top_check_api.clone();
                                let project = project_id.clone();
                                let id = t.id.clone();
                                move |_| {
                                    let Ok(pid) = project.parse::<NodeRef>() else { return };
                                    let api = api.clone();
                                    let id = id.clone();
                                    action.run(async move {
                                        client::check_proposed(&api, pid, &id, &CheckProposedRequest { revision, right }).await?;
                                        on_changed.call(());
                                        Ok(())
                                    });
                                }
                            },
                            "{label}"
                        }
                    }
                }
            }
            // What the picked thing is linked to (ADR 0110).
            if let Some(t) = chosen().and_then(|c| things.iter().find(|t| t.id == c).cloned()).filter(|t| !t.links.is_empty()) {
                div { class: "dw3-part",
                    div { class: "dw3-head", strong { "Links of {t.name}" } }
                    for l in t.links.iter() {
                        div { class: "dw3-row", key: "{l.meaning}{l.to}{l.own}",
                            span { "{l.word}" }
                            span { "{l.to_name}" }
                        }
                    }
                }
            }
            // Link the same system to the other generic things of its kind
            // at once (ADR 0110).
            if let Some(t) = chosen().and_then(|c| things.iter().find(|t| t.id == c).cloned())
                && let Some(proto) = t.proto.clone().filter(|p| !p.starts_with("generic/"))
            {
                {
                    let same: Vec<String> = things
                        .iter()
                        .filter(|o| o.kind == t.kind && o.proto.as_deref().is_some_and(|p| p.starts_with("generic/")))
                        .map(|o| o.id.clone())
                        .collect();
                    let n = same.len();
                    let api = link_api.clone();
                    let project = project_id.clone();
                    rsx! {
                        if n > 0 {
                            div { class: "dw3-row",
                                button { class: "dw-chip",
                                    title: "Make every generic one of the same kind from this too; where each is drawn and its links stay",
                                    disabled: action.busy(),
                                    onclick: move |_| {
                                        let Ok(pid) = project.parse::<NodeRef>() else { return };
                                        let api = api.clone();
                                        let same = same.clone();
                                        let proto = proto.clone();
                                        action.run(async move {
                                            let mut rev = revision;
                                            for id in same {
                                                rev = client::change_thing_proto(&api, pid, &id, &suite_draft::dto::ChangeProtoRequest { revision: rev, proto: proto.clone() }).await?.revision;
                                            }
                                            on_changed.call(());
                                            Ok(())
                                        });
                                    },
                                    "Make the other {n} generic the same"
                                }
                            }
                        }
                    }
                }
            }
            // Verified, its sheets size it (ADR 0180).
            if let Some(t) = chosen().and_then(|c| things.iter().find(|t| t.id == c && t.can_join).cloned()) {
                crate::verify_panel::VerifyPanel { key: "ver-{t.id}", project: project_id.clone(), thing: t, revision, on_changed: move |_| on_changed.call(()) }
            }
            // The systems it is in: bearing, lateral or both (ADR 0144).
            if let Some(t) = chosen().and_then(|c| things.iter().find(|t| t.id == c && t.can_join).cloned()) {
                crate::systems_panel::SystemsPanel { key: "sys-{t.id}", project: project_id.clone(), thing: t, things: things.clone(), revision, on_changed: move |_| on_changed.call(()) }
            }
            if let Some(c) = chosen().filter(|c| things.iter().any(|t| &t.id == c && t.proto.is_some())) {
                crate::thing_panel::ThingPanel { project: project_id.clone(), sheet_sizes: things.iter().any(|t| t.id == c && t.verified.as_ref().is_some_and(|v| !v.sheets.is_empty())), corners: things.iter().find(|t| t.id == c).and_then(|t| t.corners.clone()), check: things.iter().find(|t| t.id == c).and_then(|t| t.check.clone()), hardware: drawn.as_ref().and_then(|d| d.hardware.iter().find(|h| h.connection == c).cloned()), thing: c, revision, on_changed: move |_| on_changed.call(()) }
            }
            for t in things.iter().cloned() {
                div { key: "{t.id}", class: "dw3-part",
                    onclick: {
                        let id = t.id.clone();
                        move |_| chosen.set(Some(id.clone()))
                    },
                    div { class: "dw3-head",
                        strong { "{t.name}" }
                        span { class: "dw3-note", "{t.members} members" }
                    }
                    if let Some(p) = &t.proto {
                        div { class: "dw3-note", "from {p}" }
                    }
                    if let Some(v) = &t.verified {
                        div { class: if v.again.is_some() { "dw3-flag" } else { "dw3-note" },
                            if v.again.is_some() { "verified, look again" } else { "✓ verified" }
                        }
                    }
                    if !t.systems.is_empty() {
                        div { class: "dw3-note", "in {crate::systems_panel::words(&t.systems)}" }
                    }
                    if let (Some(st), Some(from)) = (&t.proposed, &t.proposed_from) {
                        div { class: "dw3-row",
                            span { class: if st == "unchecked" { "dw3-flag" } else { "dw3-note" }, "{from} ({st})" }
                            if st == "unchecked" {
                                span {
                                    for (right, label, tip) in [(true, "✓", "Right: keep it and mark its find checked"), (false, "✗", "Not there: take it out and reject its find")] {
                                        button { class: "dw-chip", title: tip,
                                            disabled: action.busy(),
                                            onclick: {
                                                let api = check_api.clone();
                                                let project = project_id.clone();
                                                let id = t.id.clone();
                                                move |e: MouseEvent| {
                                                    e.stop_propagation();
                                                    let Ok(pid) = project.parse::<NodeRef>() else { return };
                                                    let api = api.clone();
                                                    let id = id.clone();
                                                    action.run(async move {
                                                        client::check_proposed(&api, pid, &id, &CheckProposedRequest { revision, right }).await?;
                                                        on_changed.call(());
                                                        Ok(())
                                                    });
                                                }
                                            },
                                            "{label}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for f in t.flags.iter() {
                        div { class: "dw3-flag", "{f}" }
                    }
                }
            }

            h4 { "Junctions ({joined} of {junctions.len()} joined)" }
            if junctions.is_empty() {
                p { class: "dw3-note", "Where drawn things touch (a floor on a wall's top, two walls at a corner), the details that fit show here." }
            }
            for j in junctions.iter() {
                {
                    let (a, b) = (name_of(&j.a), name_of(&j.b));
                    let at = format!("{}, {}, {}", feet(j.at_in[0]), feet(j.at_in[1]), feet(j.at_in[2]));
                    let key = format!("{}.{}-{}.{}", j.a, j.a_port, j.b, j.b_port);
                    rsx! {
                        div { key: "{key}", class: "dw3-part",
                            div { class: "dw3-head",
                                span { strong { "{a}" } " {j.a_port} · " strong { "{b}" } " {j.b_port}" }
                            }
                            div { class: "dw3-note", "at {at}" }
                            {
                                let q = JunctionQuery { a: j.a.clone(), a_port: j.a_port.clone(), b: j.b.clone(), b_port: j.b_port.clone() };
                                let api = cut_api.clone();
                                let project = project_id.clone();
                                let k = key.clone();
                                let open = shown.read().as_ref().map(|(sk, _)| sk == &key).unwrap_or(false);
                                rsx! {
                                    button { class: if open { "dw-chip on" } else { "dw-chip" },
                                        title: "Cut the model here and draw the detail's section",
                                        onclick: move |_| {
                                            if open {
                                                shown.set(None);
                                                return;
                                            }
                                            let Ok(pid) = project.parse::<NodeRef>() else { return };
                                            let api = api.clone();
                                            let q = q.clone();
                                            let k = k.clone();
                                            action.run(async move {
                                                let s = client::section(&api, pid, &q).await?;
                                                shown.set(Some((k, s)));
                                                Ok(())
                                            });
                                        },
                                        if open { "Hide section" } else { "Section" }
                                    }
                                    if open {
                                        if let Some((_, s)) = shown.read().as_ref() {
                                            div { class: "dw3-section", dangerous_inner_html: "{s.svg}" }
                                        }
                                    }
                                }
                            }
                            if let Some(c) = &j.connected {
                                div { class: "dw3-note", "Joined by {c.proto.clone().unwrap_or_default()}" }
                            } else {
                                for d in j.details.iter() {
                                    {
                                        let body = ConnectRequest {
                                            revision,
                                            detail: d.proto.clone(),
                                            a: j.a.clone(),
                                            a_port: j.a_port.clone(),
                                            b: j.b.clone(),
                                            b_port: j.b_port.clone(),
                                        };
                                        let api = join_api.clone();
                                        let project = project_id.clone();
                                        rsx! {
                                            button { key: "{d.proto}", class: "dw-chip",
                                                disabled: action.busy(),
                                                title: "Join them here with {d.proto}",
                                                onclick: move |_| {
                                                    let Ok(pid) = project.parse::<NodeRef>() else { return };
                                                    let api = api.clone();
                                                    let body = body.clone();
                                                    action.run(async move {
                                                        client::connect(&api, pid, &body).await?;
                                                        on_changed.call(());
                                                        Ok(())
                                                    });
                                                },
                                                "{d.name}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            h4 { "Sheet" }
            p { class: "dw3-note", "S1: the framing plan of the highest level, a detail for each kind of joined junction, the checks and the notes, in one PDF." }
            {
                let api = sheet_api.clone();
                let project = project_id.clone();
                rsx! {
                    button { class: "dw-chip",
                        disabled: action.busy() || nothing_drawn,
                        onclick: move |_| {
                            let Ok(pid) = project.parse::<NodeRef>() else { return };
                            let api = api.clone();
                            action.run(async move {
                                let bytes = client::sheet_pdf(&api, pid).await?;
                                let saved = ses_ui::files::save_and_open("SES Sheets", "S1.pdf", &bytes).map_err(anyhow_like)?;
                                sheet_note.set(Some(format!("Saved {}", saved.display())));
                                Ok(())
                            });
                        },
                        "Print sheet (PDF)"
                    }
                    if let Some(n) = sheet_note() {
                        div { class: "dw3-note", "{n}" }
                    }
                }
            }
        }
    }
}

fn anyhow_like(message: String) -> ses_ports::client::ApiError {
    ses_ports::client::ApiError {
        status: 400,
        message,
    }
}
