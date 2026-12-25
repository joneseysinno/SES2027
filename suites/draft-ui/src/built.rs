//! Assemblies built part by part (ADR 0196): the tools that make their
//! parts, the bar that says how the one in hand works, what the model says
//! of one, and the list of what was drawn before the model held it.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{use_action, use_api, use_get};
use suite_draft::client;
use suite_draft::dto::{AssemblySummary, Bring, BringHouse, BuiltDto, DesignDto, DesignSummary, DrawingSummary, DrawnDto, DrawnThingDto, HouseDto, PlaceRequest};

use crate::commands::Side;
use crate::docks::Icon;
use crate::view::{DraftView, view_path};

/// The commands that make or relate parts, and the window's tool for each.
const TOOLS: [(&str, &str); 7] = [
    ("BL", "block"),
    ("RO", "rod"),
    ("SK", "sketch"),
    ("ME", "member"),
    ("HO", "hole"),
    ("RE", "relate"),
    ("PL", "place"),
];

pub fn tool(code: &str) -> Option<&'static str> {
    TOOLS.iter().find(|t| t.0 == code).map(|t| t.1)
}

/// The command whose tool is out.
pub fn code_of(tool: &str) -> Option<&'static str> {
    TOOLS.iter().find(|t| t.1 == tool).map(|t| t.0)
}

/// Whether the tool can make the first part. The others need parts.
pub fn starts(code: &str) -> bool {
    matches!(code, "BL" | "RO" | "SK" | "ME")
}

/// The commands at hand inside one, by what is picked.
pub fn at_hand(picked: bool) -> [&'static str; 7] {
    if picked { ["HO", "RE", "PL", "BL", "GO", "DE", "ZF"] } else { ["BL", "RO", "SK", "ME", "GO", "HO", "RE"] }
}

/// Whether a command does something inside one.
pub fn works(code: &str) -> bool {
    tool(code).is_some() || matches!(code, "UD" | "RD" | "DE" | "ZF" | "VT" | "VO" | "GO" | "SC" | "ND" | "GD" | "UN")
}

/// Take the part or group `key` out, with what is in it.
pub fn take_out(d: &mut suite_draft::design::Design, key: &str) {
    let own = key.split('#').next().unwrap_or(key).to_string();
    if d.group_at(&own).is_some() {
        let ids: Vec<String> = d.parts_in(&own).into_iter().map(|i| d.parts[i].id.clone()).collect();
        for id in ids {
            d.remove_part(&id);
        }
        d.ungroup(&own);
    } else {
        d.remove_part(&own);
    }
}

/// What a part or group is called.
pub fn called(d: &DesignDto, key: &str) -> Option<String> {
    let own = key.split('#').next().unwrap_or(key);
    let name = match (d.design.part(own), d.design.group_at(own)) {
        (Some(i), _) => &d.design.parts[i].name,
        (_, Some(g)) => &d.design.groups[g].name,
        _ => return None,
    };
    Some(if name.is_empty() || name == own { own.to_string() } else { format!("{own} {name}") })
}

/// How the tool in hand works, with what it can be set to.
#[component]
pub fn ToolBar(tool: String, shape: String, on_shape: EventHandler<String>, on_key: EventHandler<&'static str>) -> Element {
    let (name, how) = match tool.as_str() {
        "block" => ("Block", "Click a face or the grid, type a size, Enter"),
        "rod" => ("Rod", "Click its center on a face or the grid, type a size, Enter"),
        "sketch" => ("Sketch", "Click the corners; back on the first closes it. Then its depth"),
        "hole" => ("Hole", "Click a part's face, then type how wide"),
        "place" => ("Place", "Click a part (Tab takes its group), then the face it goes on"),
        "relate" => ("Relate", "Click a face, then a face of another part"),
        "member" => ("Member", "Click the start and the end, or type a length"),
        _ => return rsx! {},
    };
    let known = ses_shapes::find(&shape).is_some();
    rsx! {
        div { class: "dk-follow", role: "group", "aria-label": "{name}",
            div { class: "what", b { "{name}" } span { "{how}" } }
            if tool == "relate" {
                button { title: "Flush with it, up to it, or centered on it", onclick: move |_| on_key.call("m"), "Flush, up to, centered" }
            }
            if tool == "member" {
                ses_ui::EngineerInput { compact: true, style: if known { "width: 110px" } else { "width: 110px; border-color: #e0605a" }, list: "dw3-shapes".to_string(), text: shape.clone(),
                    title: if known { "An AISC shape or lumber: W12x26, HSS6x6x1/4, 2x10" } else { "Not a shape SES knows" },
                    on_text: move |t: String| on_shape.call(t) }
                datalist { id: "dw3-shapes", for h in ses_shapes::suggest(&shape, 40) { option { value: "{h}" } } }
                button { title: "Standing: click where, type how tall", onclick: move |_| on_key.call("v"), "Standing" }
            }
            button { "aria-label": "Put {name} away", title: "Put it away (Esc)", onclick: move |_| on_key.call("Escape"), "✕" }
        }
    }
}

/// Its one panel's icon, where the model has four.
#[component]
pub fn Rail(open: bool, on_toggle: EventHandler<()>) -> Element {
    rsx! {
        nav { class: "dk-rail r", "aria-label": "What goes with it",
            button { class: if open { "on" } else { "" }, "aria-label": "Parts and sizes", "aria-expanded": if open { "true" } else { "false" }, onclick: move |_| on_toggle.call(()),
                Icon { d: Side::What.icon(None) }
                span { class: "tip", "Parts and sizes" kbd { "Alt+5" } }
            }
        }
    }
}

/// What the model says of a picked one.
#[component]
pub fn BuiltPanel(project: String, thing: DrawnThingDto, built: BuiltDto, revision: u64, on_inside: EventHandler<()>, on_changed: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let how = if built.measured { "Measured in the field" } else { "Built part by part" };
    let parts = if built.parts == 1 { "1 part".to_string() } else { format!("{} parts", built.parts) };
    let (id, field) = (thing.id.clone(), view_path(&project, DraftView::Assembly(built.id)));
    rsx! {
        p { "{how}, {parts}. Drag its handle in the model to move it." }
        div { class: "dw3-pick",
            button { class: "dw-chip", onclick: move |_| on_inside.call(()), if built.measured { "Go inside" } else { "Go inside to change its parts" } }
            button { class: "dw-chip", disabled: action.busy(), title: "A quarter turn where it stands",
                onclick: move |_| {
                    let (api, id) = (api.clone(), id.clone());
                    let Ok(pid) = project.parse::<NodeRef>() else { return };
                    action.run(async move {
                        client::place_thing(&api, pid, &id, &PlaceRequest { revision, turn: Some((built.turn + 1) % 4), ..Default::default() }).await?;
                        on_changed.call(());
                        Ok(())
                    });
                },
                "Turn"
            }
            if built.measured {
                button { class: "dw-chip", onclick: move |_| { navigator().push(field.clone()); }, "Open its field record" }
            }
        }
        {action.error()}
    }
}

#[derive(Clone, PartialEq)]
struct Offer {
    id: NodeRef,
    name: String,
    note: String,
    look: DraftView,
}

fn parts(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// What was drawn before the model held it, brought in one at a time and
/// only when a person asks.
#[component]
pub fn BringIn(project: ReadSignal<String>, revision: u64, on_in: EventHandler<(String, String)>, on_house: EventHandler<Option<String>>, on_close: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let designs = use_get::<Vec<DesignSummary>>(move || client::designs(project()));
    let drawings = use_get::<Vec<DrawingSummary>>(move || client::drawings(project()));
    let fields = use_get::<Vec<AssemblySummary>>(move || client::assemblies(project()));
    let mut groups: Vec<(&str, Vec<Offer>)> = Vec::new();
    if let Some(Ok(l)) = &*designs.read() {
        groups.push(("Designs", l.iter().filter(|d| !d.in_model).map(|d| Offer { id: d.id, name: d.name.clone(), note: parts(d.parts, "part"), look: DraftView::Design(d.id) }).collect()));
    }
    if let Some(Ok(l)) = &*drawings.read() {
        groups.push(("Loose drawings", l.iter().filter(|d| !d.in_model && d.pieces > 0).map(|d| Offer { id: d.id, name: d.name.clone(), note: parts(d.pieces, "shape"), look: DraftView::Drawing(d.id) }).collect()));
    }
    if let Some(Ok(l)) = &*fields.read() {
        groups.push(("Field assemblies", l.iter().filter(|a| !a.in_model).map(|a| Offer { id: a.id, name: a.name.clone(), note: parts(a.parts, "part"), look: DraftView::Assembly(a.id) }).collect()));
    }
    let house = use_get::<Option<HouseDto>>(move || client::typed_building(project()));
    let typed = match &*house.read() {
        Some(Ok(h)) => h.clone().filter(|h| !h.in_model),
        _ => None,
    };
    let loading = groups.len() < 3 || house.read().is_none();
    groups.retain(|g| !g.1.is_empty());
    let failed = [designs.read().as_ref().is_some_and(|r| r.is_err()), drawings.read().as_ref().is_some_and(|r| r.is_err()), fields.read().as_ref().is_some_and(|r| r.is_err()), house.read().as_ref().is_some_and(|r| r.is_err())].contains(&true);
    // What the typed building has that was not drawn, once it was.
    let mut left_out = use_signal(Vec::<String>::new);
    let draw_api = api.clone();
    let draw = use_callback(move |_: ()| {
        let api = draw_api.clone();
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        action.run(async move {
            let d = client::bring_house(&api, pid, &BringHouse { revision }).await?;
            on_house.call(d.things.last().map(|t| t.id.clone()));
            if d.notes.is_empty() {
                on_close.call(());
            } else {
                left_out.set(d.notes);
            }
            Ok(())
        });
    });
    let bring = use_callback(move |o: Offer| {
        let api = api.clone();
        let Ok(pid) = project.peek().parse::<NodeRef>() else { return };
        action.run(async move {
            let d = client::bring(&api, pid, &Bring { revision, id: o.id }).await?;
            on_in.call((came(&d, o.id, &o.name), o.name));
            Ok(())
        });
    });
    rsx! {
        button { class: "dk-veil", style: "background: none; z-index: 7", tabindex: "-1", "aria-label": "Close the list", onpointerdown: move |_| on_close.call(()) }
        div { class: "dk-find dk-bring", "data-pop": "bring", role: "dialog", "aria-label": "Bring in what was drawn before",
            h3 { "Bring into the model" }
            p { "Each comes in beside what is already drawn. Undo takes it back out." }
            {action.error()}
            if failed { p { "A list could not be loaded. Close this and try again." } }
            if !left_out().is_empty() {
                p { role: "status", b { "The typed building is drawn beside what was there." } " Look at these before you use it:" }
                ul { for n in left_out() { li { "{n}" } } }
            }
            if left_out().is_empty() && groups.is_empty() && typed.is_none() && !failed {
                p { if loading { "Looking…" } else { "Everything drawn in this project is in the model already." } }
            }
            if let Some(h) = typed.filter(|_| left_out().is_empty()) {
                h4 { "Typed building" }
                div { class: "bring",
                    span { b { "The building typed for this project" }
                        i { {if h.framed { format!("{} pieces: floors, walls, roofs, beams and posts", h.things) } else { format!("{} pieces: floors, walls and roofs", h.things) }} } }
                    button { class: "dw-chip on", disabled: action.busy(), "aria-label": "Draw the typed building", onclick: move |_| draw.call(()), "Draw it" }
                }
            }
            for (name, l) in groups {
                h4 { key: "{name}", "{name}" }
                for o in l {
                    div { key: "{o.id}", class: "bring",
                        span { b { "{o.name}" } i { "{o.note}" } }
                        button { class: "dw-chip", title: "Open it by itself", onclick: { let look = o.look; move |_| { navigator().push(view_path(&project.peek(), look)); } }, "Look" }
                        button { class: "dw-chip on", disabled: action.busy(), "aria-label": "Bring in {o.name}", onclick: move |_| bring.call(o.clone()), "Bring in" }
                    }
                }
            }
        }
    }
}

/// What `id` is in the model, once it was brought in.
pub fn came(d: &DrawnDto, id: NodeRef, name: &str) -> String {
    d.things
        .iter()
        .find(|t| t.built.is_some_and(|b| b.id == id))
        .map(|t| t.id.clone())
        // A loose drawing is an assembly of its shapes, by its name.
        .or_else(|| d.assemblies.iter().rev().find(|a| a.name.starts_with(name)).map(|a| a.id.clone()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::cmd;

    #[test]
    fn its_commands_exist_and_work_there() {
        for code in at_hand(true).into_iter().chain(at_hand(false)).chain(TOOLS.map(|t| t.0)) {
            assert!(cmd(code).is_some() && works(code), "{code}");
        }
        assert!(at_hand(true).contains(&"GO") && at_hand(false).contains(&"GO"), "always a way back");
        assert!(TOOLS.iter().all(|t| code_of(t.1) == Some(t.0)));
        assert!(!works("WA"));
    }

    #[test]
    fn a_group_goes_with_its_parts() {
        use suite_draft::design::{Design, GroupLevel};
        use ses_units::Length;
        use ses_view::make::{DrawPlane, Made, Outline};
        let mut d = Design::default();
        for on in [None, Some("P1".to_string())] {
            d.apply(&Made::Solid {
                on,
                plane: DrawPlane { zero: Default::default(), u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0] },
                outline: Outline::Rect { a: [Length::ZERO; 2], b: [Length::inches(4); 2] },
                depth: Length::inches(1),
            })
            .unwrap();
        }
        let g = d.group(&["P2".into()], GroupLevel::Element, "Lug", "").unwrap();
        take_out(&mut d, &g);
        assert_eq!((d.parts.len(), d.groups.len()), (1, 0));
        take_out(&mut d, "P1#0");
        assert!(d.parts.is_empty());
    }
}
