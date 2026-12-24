//! Picking a holdown or strap from the maker's table, inside its detail
//! (ADR 0135): what changes its load is a row of buttons, the uplift is
//! typed, and every product says what it holds here or why it does not fit.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use suite_draft::client;
use suite_draft::dto::{CornersDto, UpliftDto, UpliftFromDto, WallCheckRequest, WallSheetDto};
use ses_ui::{use_action, use_api, use_get};

use ses_hardware::{Make, NOT_GIVEN, Offer, Site, Table, choices, offers, pounds};

pub(crate) const HARDWARE_CSS: &str = r#"
.hw-ask { display: flex; gap: 4px; align-items: center; flex-wrap: wrap; margin: 4px 0; font-size: 12px; }
.hw-ask > span { width: 62px; color: var(--muted, #5a6672); }
.hw-ask .dw-chip { padding: 1px 7px; font-size: 11px; }
.hw-from { border: 1px solid var(--line, #d9dde3); border-radius: 6px; padding: 6px 8px; margin: 6px 0; font-size: 12px; }
.hw-part { border-top: 1px solid var(--line, #d9dde3); margin-top: 4px; padding-top: 4px; }
.hw-sum { display: flex; justify-content: space-between; gap: 8px; }
.hw-table { width: 100%; border-collapse: collapse; font-size: 12px; margin-top: 6px; }
.hw-table th { text-align: left; font-weight: 500; font-size: 11px; color: var(--muted, #5a6672); padding: 2px 4px; }
.hw-table td { padding: 4px; border-top: 1px solid var(--line, #d9dde3); vertical-align: top; }
.hw-table .num { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; }
.hw-table small { display: block; color: var(--muted, #7a8494); font-size: 10px; }
.hw-table button { border: none; background: none; padding: 0; font: inherit; font-weight: 600; color: inherit; cursor: pointer; text-align: left; }
.hw-table button:disabled { cursor: default; }
.hw-table tr.go:hover { background: rgba(240, 181, 69, 0.12); }
.hw-table tr.on { background: rgba(240, 181, 69, 0.25); }
.hw-table tr.no { color: var(--muted, #8a93a0); }
.hw-best { display: inline-block; background: #2f7d4f; color: #fff; border-radius: 3px; padding: 0 4px; font-size: 10px; margin-left: 4px; }
"#;

/// What a value is called beside its buttons.
fn label(name: &str) -> &'static str {
    match name {
        "post" => "End post",
        "species" => "Wood",
        "stem" => "Concrete",
        "place" => "Where",
        "loads" => "Loads",
        "concrete" => "Cracking",
        _ => "",
    }
}

pub(crate) fn lb(v: f64) -> String {
    let n = v.round() as i64;
    if n >= 1000 { format!("{},{:03} lb", n / 1000, n % 1000) } else { format!("{n} lb") }
}

/// The table a detail with these values picks from.
pub(crate) fn table_of(values: &[(String, String)]) -> Option<Table> {
    Table::of_values(values.iter().map(|(n, _)| n.as_str()))
}

/// Whether the picker looks after this value, so nobody types it as well.
pub(crate) fn is_picked(table: Table, name: &str) -> bool {
    name == table.param() || name == "uplift" || name == "post" || table.asks().contains(&name)
}

/// The size a builder would ask for, under the product's name.
fn about(o: &Offer) -> String {
    let inch = |v: f64| ses_units::Format::default_for(ses_units::System::Imperial).format(ses_units::Length::from_in_f64(v));
    match &o.product.make {
        Make::Holdown { height, anchor, .. } => format!("{} tall, {} anchor", inch(*height), inch(*anchor)),
        Make::Cast { above, embed, .. } => format!("{} up, {} into the concrete", inch(*above), inch(*embed)),
        Make::Strap { length, .. } => format!("{} long", inch(*length)),
        Make::Coil { .. } => match &o.rating {
            Ok(r) => format!("coil, cut {}", inch(r.length.unwrap_or(0.0))),
            Err(_) => "coil".into(),
        },
    }
}

#[component]
pub fn HardwarePicker(
    table: Table,
    /// The detail's or the place's values, name and text.
    values: Vec<(String, String)>,
    /// The clear span measured in the model, inches.
    clear: Option<f64>,
    /// The end posts' depth measured in the model, inches.
    depth: Option<f64>,
    /// What the shear wall checks ask, pounds; used while none is typed.
    checked: Option<f64>,
    disabled: bool,
    on_set: EventHandler<(String, String)>,
) -> Element {
    let mut said = use_signal(|| None::<String>);
    let value = |name: &str| values.iter().find(|(n, _)| n == name).map(|(_, t)| t.trim().to_string()).unwrap_or_else(|| ses_hardware::unsaid(name).unwrap_or_default().to_string());
    let read = Site::of(values.iter().map(|(n, t)| (n.as_str(), t.as_str())));
    let wrong = read.as_ref().err().cloned();
    let mut site = read.unwrap_or_default();
    site.clear = clear;
    if let Some(d) = depth {
        site.depth = d;
    }
    let typed = site.uplift.is_some();
    site.uplift = site.uplift.or(checked);
    let now = ses_hardware::find(&value(table.param())).map(|p| p.model.clone());
    let uplift = Some(value("uplift")).filter(|t| t != NOT_GIVEN).unwrap_or_default();
    let mut asks: Vec<&'static str> = table.asks().to_vec();
    if !asks.contains(&"post") {
        asks.insert(0, "post");
    }
    rsx! {
        div { class: "hw-ask",
            span { title: "The tension to hold, allowable stress level (ASD)", "Uplift" }
            ses_ui::EngineerInput { compact: true, live: false, placeholder: match checked { Some(c) => lb(c), None => "lb, ASD".into() }, text: uplift,
                on_text: move |t: String| {
                    let t = t.trim().to_string();
                    if t.is_empty() {
                        said.set(None);
                        on_set.call(("uplift".into(), NOT_GIVEN.into()));
                    } else if let Some(v) = pounds(&t) {
                        said.set(None);
                        on_set.call(("uplift".into(), lb(v)));
                    } else {
                        said.set(Some(format!("\"{t}\" is not in pounds; type 4200 or 4.2 kip")));
                    }
                }
            }
            if !typed && checked.is_some() { small { "from the shear wall check" } }
        }
        for name in asks {
            div { key: "{name}", class: "hw-ask",
                span { "{label(name)}" }
                for c in choices(name).iter().copied() {
                    button { key: "{c}", class: if value(name).eq_ignore_ascii_case(c) { "dw-chip on" } else { "dw-chip" }, disabled,
                        onclick: move |_| on_set.call((name.to_string(), c.to_string())), "{c}" }
                }
            }
        }
        if let Some(s) = said().or(wrong) { p { class: "lib-wrong", "{s}" } }
        if table == Table::FloorStrap || table == Table::RimStrap {
            p { class: "dw3-note",
                if let Some(c) = clear {
                    "Measured across the floor, plates included: {ses_units::Format::default_for(ses_units::System::Imperial).format(ses_units::Length::from_in_f64(c))}."
                } else {
                    "The floor it crosses is measured once it is joined; until then the shortest is shown."
                }
            }
        }
        table { class: "hw-table",
            thead { tr { th { "Product" } th { "Fasteners" } th { class: "num", "Holds" } } }
            tbody {
                for o in offers(table, &site) {
                    {
                        let model = o.product.model.clone();
                        let on = now.as_deref() == Some(model.as_str());
                        let fits = o.rating.is_ok();
                        let size = about(&o);
                        let pick = model.clone();
                        rsx! {
                            tr { key: "{model}", class: if on { "on" } else if !fits || !o.enough { "no" } else { "go" },
                                td {
                                    button { disabled: disabled || on || !fits, title: if on { "Used now" } else { "Use this one" },
                                        onclick: move |_| on_set.call((table.param().to_string(), pick.clone())), "{model}" }
                                    if o.best { span { class: "hw-best", "smallest that holds" } }
                                    small { "{size}" }
                                    if let Some(new) = &o.product.replaced_by { small { "discontinued, replaced by {new}" } }
                                }
                                match &o.rating {
                                    Ok(r) => rsx! {
                                        td { "{r.fasteners}" }
                                        td { class: "num",
                                            "{lb(r.allowable)}"
                                            if let Some(u) = site.uplift { small { "{(u / r.allowable * 100.0).round()}% used" } }
                                            if let Some(d) = r.deflection { small { "stretches {d}\"" } }
                                        }
                                    },
                                    Err(why) => rsx! { td { colspan: 2, "{why}" } },
                                }
                            }
                        }
                    }
                }
            }
        }
        p { class: "dw3-note", "Allowable tension for wind or earthquake. From {table.source()}. Not checked by an engineer yet." }
        if table == Table::Holdown { p { class: "dw3-note", "The anchor bolt's grade and embedment are not sized here." } }
    }
}

/// A drawn wall's own shear wall check: opened, started, or told to read the
/// wall's openings (ADR 0177).
#[component]
pub fn CheckOf(project: String, part: UpliftFromDto, on_changed: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let pid = project.clone();
    let sheets = use_get::<Vec<WallSheetDto>>(move || client::wall_sheets(&pid));
    let sheets = match &*sheets.read() {
        Some(Ok(v)) => v.clone(),
        _ => Vec::new(),
    };
    let set = {
        let project = project.clone();
        move |(wall, body): (String, WallCheckRequest)| {
            let Ok(pid) = project.parse::<NodeRef>() else { return };
            let api = api.clone();
            action.run(async move {
                client::set_wall_check(&api, pid, &wall, &body).await?;
                on_changed.call(());
                Ok(())
            });
        }
    };
    rsx! {
        div { class: "hw-from",
            div { class: "hw-sum", span { "Shear wall check" } }
            Part { project, part: UpliftFromDto { name: "Uplift from it".into(), ..part }, sheets, busy: action.busy(), on_set: set }
            {action.error()}
        }
    }
}

/// Where the uplift at a detail comes from: the wall's shear wall check and
/// those of the walls above it, each opened, started or picked here.
#[component]
pub fn UpliftFrom(project: String, uplift: UpliftDto, on_changed: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let pid = project.clone();
    let sheets = use_get::<Vec<WallSheetDto>>(move || client::wall_sheets(&pid));
    let sheets = match &*sheets.read() {
        Some(Ok(v)) => v.clone(),
        _ => Vec::new(),
    };
    if uplift.from.is_empty() {
        return rsx! {};
    }
    let set = {
        let project = project.clone();
        move |wall: String, body: WallCheckRequest| {
            let Ok(pid) = project.parse::<NodeRef>() else { return };
            let api = api.clone();
            action.run(async move {
                client::set_wall_check(&api, pid, &wall, &body).await?;
                on_changed.call(());
                Ok(())
            });
        }
    };
    let several = uplift.from.len() > 1;
    rsx! {
        div { class: "hw-from",
            div { class: "hw-sum",
                span { if several { "Uplift, with the walls above" } else { "Uplift from the shear wall check" } }
                strong { match uplift.checked_lb { Some(v) => lb(v), None => "not known yet".to_string() } }
            }
            if let Some(t) = uplift.typed_lb { p { class: "dw3-note", "{lb(t)} is typed below, and that is what is used. Clear it to use the checks." } }
            for f in uplift.from.iter().cloned() {
                Part { key: "{f.wall}", project: project.clone(), part: f, sheets: sheets.clone(), busy: action.busy(), on_set: { let set = set.clone(); move |(wall, body)| set(wall, body) } }
            }
            if let Some(w) = placed(&uplift) { p { class: "dw3-note", "{w}" } }
            if uplift.places.len() > 2 || uplift.places.iter().any(|p| p.lb != uplift.checked_lb) {
                for p in uplift.places.iter() {
                    div { key: "{p.at}", class: "hw-sum",
                        span { "At {p.at}" }
                        if let Some(v) = p.lb { span { "{lb(v)}" } }
                    }
                }
            }
            {action.error()}
        }
    }
}

/// Which places the check's method gives, in a sentence.
fn placed(u: &UpliftDto) -> Option<String> {
    let method = u.method.to_lowercase();
    Some(match (u.method.is_empty(), u.places.len()) {
        (true, _) => "Shown at the wall's two ends until a check says where they go.".into(),
        (_, 0) => format!("Its check ({method}) needs none here, so none is drawn."),
        (_, 1) => format!("Placed by its check ({method}): 1 place."),
        (_, n) => format!("Placed by its check ({method}): {n} places."),
    })
}

/// The straps at a force-transfer wall's openings, as its sheet picked them
/// (ADR 0165). They are changed on the sheet, not here.
#[component]
pub fn CornersFrom(project: String, corners: CornersDto) -> Element {
    let c = corners;
    let sheet = c.sheet;
    rsx! {
        div { class: "hw-from",
            div { class: "hw-sum",
                span { "Straps at the opening corners" }
                strong { "{c.product}" }
            }
            p { class: "dw3-note", "Holds {lb(c.holds_lb)}, {c.fasteners}, run into the wall as far as its sheathing needs. Placed and sized by its check (force transfer around openings)." }
            for o in c.openings.iter() {
                div { key: "{o.at}", class: "hw-part",
                    div { "{o.at}" }
                    div { class: "hw-sum", span { "Start side corners" } span { "{lb(o.start_lb)}, {o.start_in:.0}\" past" } }
                    div { class: "hw-sum", span { "End side corners" } span { "{lb(o.end_lb)}, {o.end_in:.0}\" past" } }
                }
            }
            for s in c.wrong.iter() { p { key: "{s}", class: "lib-wrong", "{sentence(s)}" } }
            for s in c.says.iter() { p { key: "{s}", class: "dw3-note", "{sentence(s)}" } }
            div { class: "hw-ask",
                button { class: "dw-chip", title: "Open the sheet {c.title}",
                    onclick: move |_| { navigator().push(format!("/projects/{project}/engineering/runs/{sheet}")); }, "Open its check" }
            }
        }
    }
}

fn sentence(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).chain(['.']).collect()).unwrap_or_default()
}

/// One wall's share of an uplift.
#[component]
fn Part(project: String, part: UpliftFromDto, sheets: Vec<WallSheetDto>, busy: bool, on_set: EventHandler<(String, WallCheckRequest)>) -> Element {
    let wall = part.wall.clone();
    let ask = move |body: WallCheckRequest| on_set.call((wall.clone(), body));
    let send = { let ask = ask.clone(); move |sheet: Option<NodeRef>, off: bool| ask(WallCheckRequest { sheet, off, follow: false }) };
    let choices: Vec<ses_ui::Choice> = sheets
        .iter()
        .map(|s| ses_ui::Choice { id: s.id.to_string(), label: s.title.clone(), about: "Use this sheet for the wall".into(), group: "Shear wall sheets".into() })
        .collect();
    rsx! {
        div { class: "hw-part",
            div { class: "hw-sum",
                span { "{part.name}" }
                if let Some(v) = part.lb { span { "{lb(v)}" } }
            }
            for s in part.says.iter() { p { key: "{s}", class: if part.lb.is_none() { "lib-wrong" } else { "dw3-note" }, "{sentence(s)}" } }
            if let Some(sheet) = part.sheet {
                div { class: "hw-ask",
                    button { class: "dw-chip", title: "Open the sheet {part.title}",
                        onclick: move |_| { navigator().push(format!("/projects/{project}/engineering/runs/{sheet}")); }, "Open its check" }
                    if part.follow {
                        button { class: "dw-chip", disabled: busy, title: "The sheet reads this wall's length, height and openings from the drawing from now on. What was typed for them there is replaced.",
                            onclick: move |_| ask(WallCheckRequest { sheet: Some(sheet), off: false, follow: true }), "Use the drawing's openings" }
                    }
                    button { class: "dw-chip", disabled: busy, title: "This sheet does not check this wall. The sheet itself is kept.",
                        onclick: { let send = send.clone(); move |_| send(Some(sheet), true) }, "Not this one" }
                }
            } else if !part.past {
                div { class: "hw-ask",
                    button { class: "dw-chip", disabled: busy, title: "A new sheet with this wall's length and height; type its loads there",
                        onclick: { let send = send.clone(); move |_| send(None, false) }, "Start its check" }
                    if !choices.is_empty() {
                        ses_ui::EngineerInput { compact: true, choice: String::new(), placeholder: "or pick a sheet", choices,
                            on_choice: { let send = send.clone(); move |id: String| if let Ok(s) = id.parse::<NodeRef>() { send(Some(s), false) } } }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_details_that_name_a_connector_open_its_table() {
        let protos = ses_system::builtin_protos().unwrap();
        let mut seen = Vec::new();
        for id in protos.protos.keys() {
            let r = protos.resolve(id).unwrap();
            let values: Vec<(String, String)> = r.params.iter().map(|p| (p.item.name.clone(), p.item.text.clone())).collect();
            let Some(t) = table_of(&values) else { continue };
            seen.push(t);
            // Every value the picker shows is one the detail has, set to one
            // of its buttons, and its product is in the table and fits.
            for a in t.asks().iter().chain(&["post"]) {
                let v = values.iter().find(|(n, _)| n == a).unwrap_or_else(|| panic!("{id} has no {a}"));
                assert!(choices(a).contains(&v.1.as_str()), "{id}: {v:?}");
            }
            assert!(values.iter().any(|(n, _)| n == "uplift"), "{id}");
            let named = &values.iter().find(|(n, _)| n == t.param()).unwrap().1;
            let site = Site::of(values.iter().map(|(n, t)| (n.as_str(), t.as_str()))).unwrap();
            assert!(ses_hardware::find(named).filter(|p| p.table == t).unwrap().rate(&site).is_ok(), "{id}");
        }
        assert_eq!(seen.len(), Table::ALL.len());
    }

    #[test]
    fn the_panel_says_who_placed_them() {
        let mut u = UpliftDto::default();
        assert!(placed(&u).unwrap().contains("until a check"));
        u.method = "Perforated".into();
        assert!(placed(&u).unwrap().contains("needs none"));
        u.places = [0.0, 144.0].map(|x| suite_draft::dto::UpliftPlaceDto { along_in: x, ends: x > 0.0, at: String::new(), lb: None }).into();
        assert_eq!(placed(&u).unwrap(), "Placed by its check (perforated): 2 places.");
    }

    #[test]
    fn pounds_read_with_commas() {
        assert_eq!((lb(950.0), lb(5645.0), lb(12005.4)), ("950 lb".into(), "5,645 lb".into(), "12,005 lb".into()));
        assert_eq!(pounds(&lb(5645.0)), Some(5645.0));
    }
}
