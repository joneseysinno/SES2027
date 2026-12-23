//! Picking a holdown or strap from the maker's table, inside its detail
//! (ADR 0135): what changes its load is a row of buttons, the uplift is
//! typed, and every product says what it holds here or why it does not fit.

use dioxus::prelude::*;
use ses_hardware::{Make, NOT_GIVEN, Offer, Site, Table, choices, offers, pounds};

pub(crate) const HARDWARE_CSS: &str = r#"
.hw-ask { display: flex; gap: 4px; align-items: center; flex-wrap: wrap; margin: 4px 0; font-size: 12px; }
.hw-ask > span { width: 62px; color: var(--muted, #5a6672); }
.hw-ask .dw-chip { padding: 1px 7px; font-size: 11px; }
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
    let now = ses_hardware::find(&value(table.param())).map(|p| p.model.clone());
    let uplift = Some(value("uplift")).filter(|t| t != NOT_GIVEN).unwrap_or_default();
    let mut asks: Vec<&'static str> = table.asks().to_vec();
    if !asks.contains(&"post") {
        asks.insert(0, "post");
    }
    rsx! {
        div { class: "hw-ask",
            span { title: "The tension to hold, allowable stress level (ASD)", "Uplift" }
            ses_ui::EngineerInput { compact: true, live: false, placeholder: "lb, ASD", text: uplift,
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
    fn pounds_read_with_commas() {
        assert_eq!((lb(950.0), lb(5645.0), lb(12005.4)), ("950 lb".into(), "5,645 lb".into(), "12,005 lb".into()));
        assert_eq!(pounds(&lb(5645.0)), Some(5645.0));
    }
}
