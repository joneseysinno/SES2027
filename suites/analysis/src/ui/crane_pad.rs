use dioxus::prelude::*;
use ses_calc::crane_pad::{evaluate_crane_pad, CranePadInput, CranePadResult, ID};
use ses_ports::ProjectSummary;
use ses_ui::{act, show_error, use_api, Banner, PageHeader};

use crate::dto::*;

#[component]
pub fn CranePadScreen(project: Option<String>) -> Element {
    let api = use_api();
    let nav = navigator();
    let error = use_signal(|| None::<String>);
    // Inside a project the project is fixed; otherwise the person picks one.
    let fixed = project.clone();
    let mut project = use_signal(move || project.clone().unwrap_or_default());
    let mut title = use_signal(String::new);
    let mut reaction = use_signal(String::new);
    let mut length = use_signal(String::new);
    let mut width = use_signal(String::new);
    let mut allowable = use_signal(String::new);
    let mut self_weight = use_signal(|| "0".to_string());

    let projects = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<ProjectSummary>>("/api/project/projects").await }
        })
    };

    // The live preview runs the same calculator the server will run on save.
    let parsed = parse_input(&reaction(), &length(), &width(), &allowable(), &self_weight());
    let preview = parsed
        .as_ref()
        .ok()
        .map(|i| evaluate_crane_pad(i).map_err(|e| e.to_string()));

    let save = {
        let api = api.clone();
        let parsed = parsed.clone();
        let fixed = fixed.clone();
        move |_| {
            let api = api.clone();
            let Ok(project_id) = project().parse::<ses_ports::NodeRef>() else {
                let mut error = error;
                error.set(Some("Choose the project this run belongs to.".into()));
                return;
            };
            let Ok(input) = parsed.clone() else {
                let mut error = error;
                error.set(Some("Fill in the inputs first.".into()));
                return;
            };
            let body = NewRun {
                calculator: ID.to_string(),
                title: title(),
                input: serde_json::to_value(&input).unwrap_or_default(),
            };
            let fixed = fixed.clone();
            act(error, async move {
                let run: RunDto = api.post(&format!("/api/analysis/projects/{project_id}/runs"), &body).await?;
                match fixed {
                    Some(p) => nav.push(format!("/projects/{p}/engineering/runs/{}", run.id)),
                    None => nav.push(format!("/analysis/runs/{}", run.id)),
                };
                Ok(())
            });
        }
    };

    rsx! {
        PageHeader { title: "Crane pad bearing check", subtitle: "Outrigger reaction over pad area, against allowable ground pressure" }
        Banner { kind: "warn", message: REVIEW_NOTICE }
        {show_error(error)}
        div { class: "cols",
            div { class: "card",
                h2 { "Inputs" }
                div { class: "form-row",
                    NumberField { label: "Outrigger reaction (kips)", value: reaction, on_input: move |v| reaction.set(v) }
                    NumberField { label: "Allowable pressure (psf)", value: allowable, on_input: move |v| allowable.set(v) }
                    NumberField { label: "Pad length (ft)", value: length, on_input: move |v| length.set(v) }
                    NumberField { label: "Pad width (ft)", value: width, on_input: move |v| width.set(v) }
                    NumberField { label: "Pad self weight (kips)", value: self_weight, on_input: move |v| self_weight.set(v) }
                }
            }
            div { class: "card",
                h2 { "Result" }
                match preview {
                    None => rsx! { div { class: "empty", "Enter the inputs to see the check." } },
                    Some(Err(e)) => rsx! { Banner { kind: "error", message: e } },
                    Some(Ok(result)) => rsx! { CranePadResultView { result } },
                }
            }
        }
        div { class: "card",
            h2 { "Save this run" }
            div { class: "form-row",
                if fixed.is_none() {
                    label { class: "field", span { "Project" }
                        select { value: "{project}", onchange: move |e| project.set(e.value()),
                            option { value: "", "Select a project…" }
                            if let Some(Ok(list)) = &*projects.read() {
                                for p in list.iter().filter(|p| p.status == "active") {
                                    option { key: "{p.id}", value: "{p.id}", "{p.code} · {p.name}" }
                                }
                            }
                        } }
                }
                label { class: "field", span { "Title" }
                    input { value: "{title}", placeholder: "Pad A, 3rd pick", oninput: move |e| title.set(e.value()) } }
            }
            div { class: "muted", style: "margin-bottom:10px",
                "The server recomputes the result when you save, and keeps its own answer."
            }
            button { class: "btn primary", disabled: parsed.is_err(), onclick: save, "Save run to project" }
        }
    }
}

#[component]
fn NumberField(label: String, value: Signal<String>, on_input: EventHandler<String>) -> Element {
    rsx! {
        label { class: "field", span { "{label}" }
            input { inputmode: "decimal", value: "{value}", oninput: move |e| on_input.call(e.value()) } }
    }
}

fn parse_input(reaction: &str, length: &str, width: &str, allowable: &str, self_weight: &str) -> Result<CranePadInput, String> {
    let num = |text: &str, what: &str| -> Result<f64, String> {
        text.trim().parse::<f64>().map_err(|_| format!("{what} is not a number"))
    };
    Ok(CranePadInput {
        outrigger_reaction_kips: num(reaction, "Outrigger reaction")?,
        pad_length_ft: num(length, "Pad length")?,
        pad_width_ft: num(width, "Pad width")?,
        allowable_pressure_psf: num(allowable, "Allowable pressure")?,
        pad_self_weight_kips: if self_weight.trim().is_empty() { 0.0 } else { num(self_weight, "Pad self weight")? },
    })
}

#[component]
pub fn CranePadResultView(result: CranePadResult) -> Element {
    let verdict_class = if result.passes { "result-pass" } else { "result-fail" };
    let verdict = if result.passes { "PASSES" } else { "FAILS" };
    rsx! {
        div { style: "font-size:20px; margin-bottom:10px",
            span { class: "{verdict_class}", "{verdict}" }
            span { class: "muted", "  demand/capacity {result.demand_capacity_ratio:.2}" }
        }
        div { class: "kv",
            div { class: "k", "Contact area" } div { "{result.area_sf:.1} sf" }
            div { class: "k", "Total load" } div { "{result.total_load_kips:.1} kips" }
            div { class: "k", "Applied pressure" } div { "{result.applied_pressure_psf:.0} psf" }
            div { class: "k", "Smallest square pad" } div { "{result.min_square_pad_side_ft:.2} ft per side" }
        }
        h3 { style: "margin-top:14px", "Assumptions" }
        ul { class: "muted", style: "margin:0; padding-left:18px",
            for a in result.assumptions.iter() {
                li { "{a}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_reports_which_field_is_wrong() {
        let ok = parse_input("60", "6", "6", "2500", "").unwrap();
        assert_eq!(ok.pad_self_weight_kips, 0.0);
        assert_eq!(parse_input("x", "6", "6", "2500", "0").unwrap_err(), "Outrigger reaction is not a number");
        assert!(parse_input("60", "6", "", "2500", "0").unwrap_err().starts_with("Pad width"));
    }
}
