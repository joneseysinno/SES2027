//! A drawn thing's properties (ADR 0093): each value with where it comes
//! from (this thing, or the prototype that says it), a reset back to the
//! prototype's, the prototypes it could be made from instead, "update"
//! when its prototype has changed, and "save as variation" to put a
//! project's tweak into the library. A typed value is sent when you leave
//! the box; the thing's size and members follow on the server.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{use_action, use_api};
use suite_draft::client;
use suite_draft::dto::{
    ChangeProtoRequest, PlaceRequest, SetValuesRequest, ThingPropsDto, VariationRequest,
};

/// What a roof's value is called beside its box (ADR 0189); None shows its
/// own name.
fn roof_label(name: &str, shed: bool) -> Option<&'static str> {
    Some(match name {
        "pitch" => "Pitch in 12",
        "along" if shed => "Slopes up",
        "along" => "Ridge runs",
        "heel" => "Heel height",
        "overhang" => "Eave overhang",
        "rake" => "Gable overhang",
        "depth" => "Plate to peak",
        "room_width" => "Room width",
        "room_height" => "Room height",
        "top_chord" => "Top chord",
        "bottom_chord" => "Bottom chord",
        "floor_chord" => "Floor chord",
        "ceiling_tie" => "Ceiling tie",
        "side_wall" => "Side wall",
        "girder_in" => "Girder set in",
        "girder_top" => "Girder top chord",
        "girder_bottom" => "Girder bottom chord",
        "girder_web" => "Girder webs",
        "hip" => "Hip rafter",
        "corner_rafter" => "Corner rafters",
        "corner_joist" => "Corner joists",
        _ => return None,
    })
}

/// The ways a roof can lie on its walls. Only a shed is not the same from
/// both sides.
fn ways(shed: bool) -> Vec<ses_ui::Choice> {
    let all: &[(&str, &str)] = if shed {
        &[("longer", "Across the short way"), ("longer turned", "Across the short way, other side"), ("shorter", "Along the long way"), ("shorter turned", "Along the long way, other end")]
    } else {
        &[("longer", "The longer way"), ("shorter", "The shorter way")]
    };
    all.iter().map(|(id, label)| ses_ui::Choice { id: (*id).into(), label: (*label).into(), about: String::new(), group: String::new() }).collect()
}

#[component]
pub fn ThingPanel(
    project: String,
    thing: String,
    revision: u64,
    /// Its analysis sheets size it, so no other sizes are offered (ADR 0180).
    sheet_sizes: bool,
    /// The maker's connector this is, when it is a detail that has one.
    #[props(default)]
    hardware: Option<suite_draft::dto::HardwareDto>,
    /// The corner straps its shear wall check asks for, when it is a wall.
    #[props(default)]
    corners: Option<suite_draft::dto::CornersDto>,
    /// Its own shear wall check, when it is a wall.
    #[props(default)]
    check: Option<suite_draft::dto::UpliftFromDto>,
    on_changed: EventHandler<()>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut var_id = use_signal(String::new);
    let mut var_name = use_signal(String::new);
    let mut show_graph = use_signal(|| false);
    let props = {
        let api = api.clone();
        let (project, thing) = (project.clone(), thing.clone());
        use_resource(use_reactive!(|(project, thing, revision)| {
            let api = api.clone();
            let _ = revision;
            async move {
                let pid: NodeRef = project.parse().map_err(|_| "no project".to_string())?;
                client::thing_props(&api, pid, &thing)
                    .await
                    .map_err(|e| e.to_string())
            }
        }))
    };
    let p: Option<ThingPropsDto> = match &*props.read() {
        Some(Ok(p)) => Some(p.clone()),
        Some(Err(why)) => return rsx! { div { class: "dw3-note", "{why}" } },
        None => None,
    };
    let Some(p) = p else {
        return rsx! { div { class: "dw3-note", "Reading its properties…" } };
    };
    let pid: Option<NodeRef> = project.parse().ok();
    let rev = p.revision;
    let send = {
        let api = api.clone();
        let thing = thing.clone();
        move |set: Vec<(String, Option<String>)>| {
            let Some(pid) = pid else { return };
            let api = api.clone();
            let thing = thing.clone();
            action.run(async move {
                client::set_thing_values(
                    &api,
                    pid,
                    &thing,
                    &SetValuesRequest { revision: rev, set },
                )
                .await?;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let change = {
        let api = api.clone();
        let thing = thing.clone();
        move |proto: String| {
            let Some(pid) = pid else { return };
            let api = api.clone();
            let thing = thing.clone();
            action.run(async move {
                client::change_thing_proto(
                    &api,
                    pid,
                    &thing,
                    &ChangeProtoRequest {
                        revision: rev,
                        proto,
                    },
                )
                .await?;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let update = {
        let api = api.clone();
        let thing = thing.clone();
        move |_| {
            let Some(pid) = pid else { return };
            let api = api.clone();
            let thing = thing.clone();
            action.run(async move {
                client::update_thing(&api, pid, &thing, rev).await?;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let save_var = {
        let api = api.clone();
        let thing = thing.clone();
        let base = p.proto.clone();
        move |_| {
            let Some(pid) = pid else { return };
            let api = api.clone();
            let thing = thing.clone();
            let id = var_id.peek().trim().to_string();
            let id = if id.is_empty() {
                format!("{base}-v")
            } else {
                id
            };
            let name = var_name.peek().trim().to_string();
            action.run(async move {
                client::save_variation(
                    &api,
                    pid,
                    &thing,
                    &VariationRequest {
                        revision: rev,
                        id,
                        name,
                    },
                )
                .await?;
                var_id.set(String::new());
                var_name.set(String::new());
                on_changed.call(());
                Ok(())
            });
        }
    };
    let place = {
        let api = api.clone();
        let thing = thing.clone();
        move |req: PlaceRequest| {
            let Some(pid) = pid else { return };
            let api = api.clone();
            let thing = thing.clone();
            action.run(async move {
                client::place_thing(
                    &api,
                    pid,
                    &thing,
                    &PlaceRequest {
                        revision: rev,
                        ..req
                    },
                )
                .await?;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let keep = {
        let api = api.clone();
        let thing = thing.clone();
        move |keep: Vec<suite_draft::dto::SizeOfferDto>, drawn: usize| {
            let Some(pid) = pid else { return };
            let api = api.clone();
            let thing = thing.clone();
            action.run(async move {
                client::keep_sizes(&api, pid, &thing, &suite_draft::dto::KeepSizesRequest { revision: rev, keep, drawn }).await?;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let delete = {
        let api = api.clone();
        let thing = thing.clone();
        move |_| {
            let Some(pid) = pid else { return };
            let api = api.clone();
            let thing = thing.clone();
            action.run(async move {
                client::delete_thing(&api, pid, &thing, rev).await?;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let fmt = |inches: f64| {
        ses_units::Format::default_for(ses_units::System::Imperial)
            .format(ses_units::Length::from_in_f64(inches))
    };
    let read = |t: &str| {
        ses_units::parse(t, ses_units::System::Imperial)
            .ok()
            .map(|l| l.to_in_f64())
    };
    let at = p.at_in;
    let changed = p.values.iter().filter(|v| v.from == "here").count();
    // The Made from slot (ADR 0110): Generic first, then the library's of its
    // kind that are drawn the same way. Linking keeps where it is drawn
    // and its links; only its members and details change.
    let group = |id: &str| if id.starts_with("generic/") { "Generic (a plain box)".to_string() } else { "From the library".to_string() };
    let mut choices: Vec<ses_ui::Choice> = vec![ses_ui::Choice {
        id: p.proto.clone(),
        label: p.proto_name.clone(),
        about: "Linked now".into(),
        group: group(&p.proto),
    }];
    let mut others: Vec<&suite_draft::dto::DetailOfferDto> = p.alternatives.iter().collect();
    others.sort_by_key(|a| (!a.proto.starts_with("generic/"), a.name.clone()));
    choices.extend(others.into_iter().map(|a| ses_ui::Choice {
        id: a.proto.clone(),
        label: a.name.clone(),
        about: if a.proto.starts_with("generic/") {
            "Back to a generic box: keeps where it is drawn and its links".to_string()
        } else {
            format!("{}: keeps where it is drawn and its links; sizes you typed that it also has are kept", a.proto)
        },
        group: group(&a.proto),
    }));

    // A joined detail is where its two things meet: it has no corner,
    // length or turn of its own.
    let detail = p.kind.starts_with("connection");
    let fixed = detail || p.in_wall_in.is_some();
    let pairs: Vec<(String, String)> = p.values.iter().map(|v| (v.name.clone(), v.text.clone())).collect();
    let table = crate::hardware_panel::table_of(&pairs);

    let roof = p.kind.starts_with("roof");
    let shed = !p.values.iter().any(|v| v.name == "ridge" || v.name == "top_chord");

    rsx! {
        div { class: "dw3-part picked",
            div { class: "dw3-head",
                strong { "{p.name}" }
                span { class: "dw3-note", if p.checked { "checked" } else { "unchecked" } }
            }
            div { class: "dw3-row",
                span { title: "What it is made from: Generic is a box at the office's default size; one from the library brings its members, details and checks", if detail { "Detail" } else { "Made from" } }
                ses_ui::EngineerInput {
                    compact: true,
                    choice: p.proto.clone(),
                    choices,
                    on_choice: {
                        let current = p.proto.clone();
                        let change = change.clone();
                        move |id: String| if id != current { change(id) }
                    },
                }
            }
            // A door or window is by its wall's ends (ADR 0177). Its width,
            // height and sill are values of its own, below.
            if let (Some(long), Some(wide)) = (p.in_wall_in, p.length_in) {
                for (label, now, start) in [("From the wall's start", at[0], true), ("To the wall's end", long - at[0] - wide, false)] {
                    div { key: "{label}", class: "dw3-row",
                        span { "{label}" }
                        ses_ui::EngineerInput { compact: true, live: false, text: fmt(now), on_text: {
                            let place = place.clone();
                            move |t: String| if let Some(u) = read(&t) {
                                let u = if start { u } else { long - wide - u };
                                place(PlaceRequest { at_in: Some([u, at[1]]), ..Default::default() })
                            }
                        } }
                    }
                }
                p { class: "dw3-note", "Width, height and sill are the rough opening. The header, kings and trimmers are starting sizes. Verify the wall and a sheet sizes the header; nothing checks the kings and trimmers yet." }
            }
            if !fixed { div { class: "dw3-row",
                span { "Corner at" }
                ses_ui::EngineerInput { compact: true, live: false, text: fmt(at[0]), on_text: {
                    let place = place.clone();
                    move |t: String| if let Some(u) = read(&t) { place(PlaceRequest { at_in: Some([u, at[1]]), ..Default::default() }) }
                } }
                ses_ui::EngineerInput { compact: true, live: false, text: fmt(at[1]), on_text: {
                    let place = place.clone();
                    move |t: String| if let Some(v) = read(&t) { place(PlaceRequest { at_in: Some([at[0], v]), ..Default::default() }) }
                } }
            } }
            if let Some(len) = p.length_in.filter(|_| !fixed) {
                div { class: "dw3-row",
                    span { "Length" }
                    ses_ui::EngineerInput { compact: true, live: false, text: fmt(len), on_text: {
                        let place = place.clone();
                        move |t: String| if let Some(l) = read(&t) { place(PlaceRequest { length_in: Some(l), ..Default::default() }) }
                    } }
                }
            }
            div { class: "dw3-row",
                if !fixed {
                    button { class: "dw-chip", title: "Turn a quarter turn about its corner", disabled: action.busy(),
                        onclick: {
                            let place = place.clone();
                            let turn = p.turn;
                            move |_| place(PlaceRequest { turn: Some((turn + 1) % 4), ..Default::default() })
                        },
                        "⟳ Turn"
                    }
                }
                button { class: "dw-chip", title: "Take it out of the model, with the connections that join it", disabled: action.busy(), onclick: delete, "Delete" }
            }
            if p.out_of_date {
                div { class: "dw3-flag",
                    "Its prototype has changed since it was drawn. "
                    button { class: "dw-chip", disabled: action.busy(), onclick: update, "Update" }
                }
            }
            if let Some(c) = check.clone() { crate::hardware_panel::CheckOf { project: project.clone(), part: c, on_changed } }
            if let Some(c) = corners.clone() { crate::hardware_panel::CornersFrom { project: project.clone(), corners: c } }
            if let Some(table) = table {
                {
                    let h = hardware.clone();
                    let picked = send.clone();
                    let reset = send.clone();
                    let mine: Vec<(String, Option<String>)> = p.values.iter().filter(|v| v.from == "here" && crate::hardware_panel::is_picked(table, &v.name)).map(|v| (v.name.clone(), None)).collect();
                    rsx! {
                        if let Some(h) = h.as_ref() {
                            crate::hardware_panel::UpliftFrom { project: project.clone(), uplift: h.uplift.clone(), on_changed }
                        }
                        for w in h.iter().flat_map(|h| h.wrong.iter()) { p { key: "{w}", class: "lib-wrong", "{w}" } }
                        p { class: "dw3-note", "A pick here is for this place only. The Details tab changes all of them." }
                        crate::hardware_panel::HardwarePicker {
                            table, values: pairs.clone(), clear: h.as_ref().and_then(|h| h.clear_in), depth: h.as_ref().map(|h| h.depth_in), checked: h.as_ref().and_then(|h| h.uplift.checked_lb),
                            disabled: action.busy(),
                            on_set: move |(name, text)| picked(vec![(name, Some(text))]),
                        }
                        if !mine.is_empty() {
                            button { class: "dw-chip", disabled: action.busy(), onclick: move |_| reset(mine.clone()), "Use the detail's again" }
                        }
                    }
                }
            }
            for f in p.facts.iter() { p { key: "{f}", class: "dw3-note", "{f}" } }
            for v in p.values.iter().filter(|v| table.is_none_or(|t| !crate::hardware_panel::is_picked(t, &v.name))) {
                {
                    let name = v.name.clone();
                    let here = v.from == "here";
                    let formula = v.text.trim_start().starts_with('=');
                    let from = if here { format!("changed here (prototype: {})", v.default.clone().unwrap_or_default()) } else { format!("from {}", v.from) };
                    let send_one = send.clone();
                    let reset = send.clone();
                    let reset_name = name.clone();
                    let label = if roof { roof_label(&name, shed) } else { (name == ses_system::ALONG).then_some("Joists run") }.unwrap_or(&v.name).to_string();
                    let ways = if name == ses_system::ALONG { ways(shed) } else { Vec::new() };
                    let way = v.text.clone();
                    rsx! {
                        div { key: "{name}", class: "dw3-row", title: "{from}",
                            span { class: if here { "dw3-changed" } else { "" }, "{label}" }
                            if ways.is_empty() {
                                ses_ui::EngineerInput {
                                    compact: true,
                                    live: false,
                                    text: v.text.clone(),
                                    on_text: move |t: String| send_one(vec![(name.clone(), Some(t))]),
                                }
                            } else {
                                ses_ui::EngineerInput {
                                    compact: true,
                                    choice: way.clone(),
                                    choices: ways,
                                    on_choice: move |id: String| if id != way { send_one(vec![(name.clone(), Some(id))]) },
                                }
                            }
                            if formula && !v.worth.is_empty() {
                                span { class: "dw3-note", "{v.worth}" }
                            }
                            if here {
                                button { class: "dw-chip", title: "Take the prototype's value back", disabled: action.busy(),
                                    onclick: move |_| reset(vec![(reset_name.clone(), None)]),
                                    "↺"
                                }
                            }
                        }
                    }
                }
            }
            if changed > 0 {
                div { class: "dw3-note", "{changed} changed here. Save them as a variation in this project's library (Save to office library there shares it with other jobs):" }
                div { class: "dw3-row",
                    span { "Id" }
                    ses_ui::EngineerInput { compact: true, placeholder: "{p.proto}-v", text: var_id(), on_text: move |t: String| var_id.set(t) }
                }
                div { class: "dw3-row",
                    span { "Name" }
                    ses_ui::EngineerInput { compact: true, placeholder: "{p.proto_name}, mine", text: var_name(), on_text: move |t: String| var_name.set(t) }
                }
                button { class: "dw-chip", disabled: action.busy(), onclick: save_var, "Save as variation" }
            }
            if p.family.len() > 1 {
                div { class: "dw3-note", "Family: {p.family.join(\" · \")}" }
            }
            if let Some(z) = p.sizing.as_ref().filter(|_| !sheet_sizes) {
                div { class: "dw3-head", span { "Size" } span { class: "dw3-note", if z.method.is_empty() { "by hand" } else { "{z.method}" } } }
                if z.recheck {
                    div { class: "dw3-flag", "What bears on it changed since these were kept: check them again" }
                }
                for (k, o) in z.kept.iter().enumerate() {
                    div { key: "k{k}", class: "dw3-row", title: "{o.family}: {o.governs}, ratio {o.ratio:.2}",
                        span { if z.drawn == Some(k) { "● " } else { "○ " } "{o.label}" }
                        span { class: "dw3-note", {if z.drawn == Some(k) { "drawn".to_string() } else { "builder option".to_string() }} }
                        if z.drawn != Some(k) {
                            button { class: "dw-chip", title: "Draw this one; the others print as alternates", disabled: action.busy(),
                                onclick: {
                                    let keep = keep.clone();
                                    let kept = z.kept.clone();
                                    move |_| keep(kept.clone(), k)
                                },
                                "Draw this"
                            }
                        }
                        button { class: "dw-chip", title: "Drop this option", disabled: action.busy(),
                            onclick: {
                                let keep = keep.clone();
                                let mut kept = z.kept.clone();
                                let d = z.drawn.unwrap_or(0);
                                move |_| {
                                    kept.remove(k);
                                    let d = if d > k { d - 1 } else if d == k { 0 } else { d };
                                    keep(kept.clone(), d.min(kept.len().saturating_sub(1)))
                                }
                            },
                            "✕"
                        }
                    }
                }
                if !z.offers.is_empty() {
                    div { class: "dw3-note", "Offered from its loads (lightest that passes in each family):" }
                }
                for (k, o) in z.offers.iter().enumerate() {
                    div { key: "o{k}", class: "dw3-row", title: "{o.governs} governs",
                        span { "{o.label}" }
                        span { class: "dw3-note", "{o.family} · {o.ratio:.2}" }
                        button { class: "dw-chip", title: "Keep it and draw it", disabled: action.busy(),
                            onclick: {
                                let keep = keep.clone();
                                let mut kept = z.kept.clone();
                                let o = o.clone();
                                move |_| {
                                    let i = kept.iter().position(|x| x.label == o.label).unwrap_or_else(|| { kept.push(o.clone()); kept.len() - 1 });
                                    keep(kept.clone(), i)
                                }
                            },
                            "Use"
                        }
                        button { class: "dw-chip", title: "Keep it as a builder option; what is drawn stays", disabled: action.busy(),
                            onclick: {
                                let keep = keep.clone();
                                let mut kept = z.kept.clone();
                                let o = o.clone();
                                let d = z.drawn.unwrap_or(0);
                                move |_| {
                                    if !kept.iter().any(|x| x.label == o.label) {
                                        kept.push(o.clone());
                                    }
                                    keep(kept.clone(), d)
                                }
                            },
                            "+ Option"
                        }
                    }
                }
                for (k, n) in z.notes.iter().enumerate() {
                    div { key: "zn{k}", class: "dw3-note", "{n}" }
                }
            }
            if let Some(l) = p.loads.as_ref() {
                div { class: "dw3-head", span { "Loads (from what bears on it)" } }
                if !roof && !p.kind.starts_with("floor") {
                    div { class: "dw3-note", "Span {ft(l.span_in)} · length {ft(l.length_in)}" }
                }
                if !l.supports.is_empty() {
                    div { class: "dw3-note", "Bears on {l.supports.join(\", \")}" }
                }
                for (k, x) in l.lines.iter().enumerate() {
                    div { key: "{k}", class: "dw3-row", title: "{x.why}",
                        span { "{x.load}" }
                        span { {load_text(x)} }
                        span { class: "dw3-note", "from {x.from}" }
                    }
                }
                if !l.totals.is_empty() {
                    div { class: "dw3-note",
                        {format!("In all: {}", l.totals.iter().map(|(k, v)| format!("{k} {v:.0} lb")).collect::<Vec<_>>().join(", "))}
                    }
                }
                for (k, n) in l.notes.iter().enumerate() {
                    div { key: "n{k}", class: "dw3-note", "{n}" }
                }
            }
            button { class: "dw-chip", title: "See and change what it is made of: its parts, patterns, values and how they join",
                onclick: move |_| show_graph.toggle(), if show_graph() { "Hide graph" } else { "Open graph" } }
            if show_graph() {
                crate::graph_panel::GraphPanel {
                    project: project.clone(),
                    of: crate::graph_panel::GraphOf::Thing { id: thing.clone(), proto: p.proto.clone(), revision: rev },
                    on_changed: move |_| on_changed.call(()),
                    on_close: move |_| show_graph.set(false),
                }
            }
            {action.error()}
        }
    }
}

fn ft(inches: f64) -> String {
    ses_units::Format::default_for(ses_units::System::Imperial).format(ses_units::Length::from_in_f64(inches))
}

/// One load line: a spread load in plf, or a point load in lb and where.
fn load_text(x: &suite_draft::dto::LoadLineDto) -> String {
    match (x.plf, x.lb) {
        (Some(w), _) => format!("{w:.0} plf"),
        (None, Some(p)) => match x.at_in {
            Some(at) => format!("{p:.0} lb at {}", ft(at)),
            None => format!("{p:.0} lb"),
        },
        _ => String::new(),
    }
}
