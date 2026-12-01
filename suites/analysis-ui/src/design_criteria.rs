//! Design-criteria slice screens: site, seismic, snow, wind, building loads.
//! All share one project criteria store via [`super::criteria_save`].

use dioxus::prelude::*;
use serde::Deserialize;
use ses_criteria::{
    BuildingSurface, DesignCriteria, LiveLoadOccupancy, RiskCategory, SiteClass, SurfaceKind,
    WindExposure, evaluate_building_loads, evaluate_seismic, evaluate_site, evaluate_snow,
    evaluate_wind_site,
};
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Button, Commands, EmptyState, EngineerInput, KeyValue, Page, Pod, ProjectSelect, Tone,
    bump_generation, use_action, use_api, use_get_when, use_page_generation, use_project_scope,
    use_sheet,
};
use suite_analysis::client;
use suite_analysis::dto::*;

use super::criteria_save::{use_project_criteria, ProjectCriteriaSave};
use super::history::HistoryRestore;

#[derive(Deserialize)]
struct ProjectDetailHead {
    project: ProjectSiteHead,
}

#[derive(Deserialize)]
struct ProjectSiteHead {
    site: SiteHead,
}

#[derive(Deserialize, Clone, Default)]
struct SiteHead {
    #[serde(default)]
    address: String,
    #[serde(default)]
    city: String,
    #[serde(default)]
    state: String,
}

impl SiteHead {
    fn one_line(&self) -> String {
        [&self.address, &self.city, &self.state]
            .into_iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn status_commands(save: ProjectCriteriaSave) -> Element {
    let status_text = (save.status)();
    let rev = (save.revision)();
    let dirty = save.dirty();
    rsx! {
        if !status_text.is_empty() {
            span { class: "save-status", "{status_text} · rev {rev}" }
        }
        Button {
            busy: (save.busy)(),
            onclick: move |_| save.save_now(),
            if dirty { "Save" } else { "Saved" }
        }
    }
}

fn project_picker(save: ProjectCriteriaSave, scope: Option<ReadSignal<String>>) -> Element {
    if scope.is_some() {
        return rsx! {};
    }
    rsx! {
        Pod { title: "Project",
            ProjectSelect { value: save.picked, active_only: true }
        }
    }
}

fn use_history_restore(save: ProjectCriteriaSave, generation: Signal<u64>) {
    if let Some(HistoryRestore(mut restore)) = try_use_context::<HistoryRestore>() {
        use_effect(move || {
            let Some(entry) = restore() else {
                return;
            };
            if let Ok(parsed) = serde_json::from_value::<DesignCriteria>(entry.input.clone()) {
                save.restore(parsed);
                bump_generation(generation);
            }
            restore.set(None);
        });
    }
}

/// Legacy route / entry: open Site.
#[component]
pub fn DesignCriteriaWorkbench() -> Element {
    rsx! { SiteCriteriaWorkbench {} }
}

#[component]
pub fn SiteCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    let mut criteria = save.criteria;

    let project_id = {
        let picked = save.picked;
        move || match scope {
            Some(id) => id(),
            None => picked(),
        }
    };
    let site_head = use_get_when::<ProjectDetailHead>(move || {
        let id = project_id();
        (!id.is_empty()).then(|| format!("/api/project/projects/{id}"))
    });
    use_effect(move || {
        if let Some(Ok(Some(head))) = &*site_head.read() {
            let line = head.project.site.one_line();
            criteria.with_mut(|c| {
                if c.site.address.trim().is_empty() && !line.is_empty() {
                    c.site.address = line;
                }
            });
        }
    });

    use_history_restore(save, generation);

    let preview = use_sheet(generation, move || evaluate_site(&criteria()));
    let sheet = preview().ok();
    let err = preview().err().map(|e| e.to_string());
    let c = criteria();
    let on_commit = move |_| save.save_now();

    rsx! {
        Page {
            title: "Site",
            subtitle: Some("Address, Risk Category, and site class".into()),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { title: "Site",
                label { class: "field",
                    span { "Address" }
                    input {
                        value: "{c.site.address}",
                        oninput: move |e| {
                            criteria.with_mut(|cr| cr.site.address = e.value());
                            bump_generation(generation);
                        },
                    }
                }
                div { class: "row2", style: "display:grid;grid-template-columns:1fr 1fr;gap:10px;",
                    EngineerInput {
                        label: "Latitude",
                        value: c.site.latitude,
                        optional: true,
                        on_value: move |v: Option<f64>| {
                            criteria.with_mut(|cr| cr.site.latitude = v);
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Longitude",
                        value: c.site.longitude,
                        optional: true,
                        on_value: move |v: Option<f64>| {
                            criteria.with_mut(|cr| cr.site.longitude = v);
                            bump_generation(generation);
                        },
                    }
                }
                label { class: "field",
                    span { "Risk Category" }
                    select {
                        value: "{c.site.risk_category.id()}",
                        onchange: move |e| {
                            let v = e.value();
                            criteria.with_mut(|cr| {
                                cr.site.risk_category = RiskCategory::from_id(&v);
                                cr.snow.snow_is = cr.site.risk_category.snow_importance();
                            });
                            bump_generation(generation);
                        },
                        option { value: "I", "I" }
                        option { value: "II", "II" }
                        option { value: "III", "III" }
                        option { value: "IV", "IV" }
                    }
                }
                label { class: "field",
                    span { "Site class" }
                    select {
                        value: "{c.site.site_class.id()}",
                        onchange: move |e| {
                            let v = e.value();
                            criteria.with_mut(|cr| cr.site.site_class = SiteClass::from_id(&v));
                            bump_generation(generation);
                        },
                        option { value: "Default", "Default (C/CD/D envelope)" }
                        option { value: "A", "A" }
                        option { value: "B", "B" }
                        option { value: "BC", "BC" }
                        option { value: "C", "C" }
                        option { value: "CD", "CD" }
                        option { value: "D", "D" }
                        option { value: "DE", "DE" }
                        option { value: "E", "E" }
                        option { value: "F", "F (geotech required)" }
                    }
                }
            }
        }
        Page { title: "Sheet",
            notices: rsx! {
                if let Some(e) = err.clone() {
                    Banner { tone: Tone::Bad, message: e }
                }
            },
            Pod { title: "Site criteria",
                match sheet {
                    None => rsx! { EmptyState { message: "Enter site values to see the sheet." } },
                    Some(s) => rsx! {
                        KeyValue { rows: vec![
                            ("Risk Category".into(), s.risk_category.clone()),
                            ("Site class".into(), s.site_class.clone()),
                            ("Address".into(), s.address.clone()),
                            ("Matched address".into(), s.matched_address.clone()),
                            ("Latitude".into(), s.latitude.map(|v| format!("{v}")).unwrap_or_default()),
                            ("Longitude".into(), s.longitude.map(|v| format!("{v}")).unwrap_or_default()),
                        ] }
                        h3 { style: "margin-top:14px", "Assumptions" }
                        ul { class: "muted assumptions",
                            for a in s.assumptions.iter() {
                                li { "{a}" }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[component]
pub fn SeismicCriteriaWorkbench() -> Element {
    let api = use_api();
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    let mut criteria = save.criteria;

    use_history_restore(save, generation);

    let preview = use_sheet(generation, move || evaluate_seismic(&criteria()));
    let sheet = preview().ok();
    let err = preview().err().map(|e| e.to_string());
    let c = criteria();
    let on_commit = move |_| save.save_now();

    let do_lookup = {
        let api = api.clone();
        move |_| {
            let project = save.project_id();
            let Ok(_project_ref) = project.parse::<NodeRef>() else {
                return action.fail("Choose the project these criteria belong to.");
            };
            let site = criteria();
            let body = SeismicLookupRequest {
                address: site.site.address.clone(),
                risk_category: site.site.risk_category.id().to_string(),
                site_class: site.site.site_class.id().to_string(),
                latitude: site.site.latitude,
                longitude: site.site.longitude,
                matched_address: None,
            };
            action.run({
                let api = api.clone();
                async move {
                    let resp = client::lookup_seismic(&api, &body).await?;
                    criteria.with_mut(|cr| {
                        cr.site.matched_address = resp.matched_address;
                        cr.site.latitude = Some(resp.latitude);
                        cr.site.longitude = Some(resp.longitude);
                        cr.seismic = Some(resp.seismic);
                    });
                    bump_generation(generation);
                    save.save_now();
                    Ok(())
                }
            });
        }
    };

    rsx! {
        Page {
            title: "Seismic",
            subtitle: Some("USGS ASCE 7-22 design values".into()),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { title: "Site context",
                KeyValue { rows: vec![
                    ("Address".into(), c.site.address.clone()),
                    ("Risk Category".into(), c.site.risk_category.id().to_string()),
                    ("Site class".into(), c.site.site_class.id().to_string()),
                ] }
                Commands {
                    Button {
                        busy: action.busy(),
                        onclick: do_lookup,
                        "Look up seismic (USGS)"
                    }
                }
            }
        }
        Page { title: "Sheet",
            notices: rsx! {
                if let Some(e) = err.clone() {
                    Banner { tone: Tone::Bad, message: e }
                }
            },
            Pod { title: "Seismic design values",
                match sheet.as_ref().and_then(|s| s.seismic.as_ref()) {
                    None => rsx! { EmptyState { message: "Look up seismic to freeze USGS values on this project." } },
                    Some(s) => rsx! {
                        KeyValue { rows: vec![
                            ("Matched address".into(), c.site.matched_address.clone()),
                            ("SDS".into(), format!("{:.3} g", s.sds)),
                            ("SD1".into(), format!("{:.3} g", s.sd1)),
                            ("SDC".into(), s.sdc.clone()),
                            ("SS".into(), format!("{:.3} g", s.ss)),
                            ("S1".into(), format!("{:.3} g", s.s1)),
                            ("SMS".into(), format!("{:.3} g", s.sms)),
                            ("SM1".into(), format!("{:.3} g", s.sm1)),
                            ("PGA_M".into(), format!("{:.3} g", s.pgam)),
                            ("TL".into(), format!("{:.1} s", s.tl)),
                            ("Ts".into(), format!("{:.3} s", s.ts)),
                            ("T0".into(), format!("{:.3} s", s.t0)),
                            ("USGS date".into(), s.response_date.clone()),
                        ] }
                    },
                }
            }
        }
    }
}

#[component]
pub fn SnowCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    let mut criteria = save.criteria;
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || evaluate_snow(&criteria()));
    let sheet = preview().ok();
    let err = preview().err().map(|e| e.to_string());
    let c = criteria();
    let on_commit = move |_| save.save_now();

    rsx! {
        Page {
            title: "Snow",
            subtitle: Some("ASCE 7-22 ground and flat-roof snow".into()),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { title: "Snow",
                EngineerInput {
                    label: "Ground snow pg", unit: "psf", value: Some(c.snow.ground_snow_psf),
                    on_value: move |v: Option<f64>| if let Some(v) = v {
                        criteria.with_mut(|cr| cr.snow.ground_snow_psf = v);
                        bump_generation(generation);
                    },
                }
                div { class: "row2", style: "display:grid;grid-template-columns:1fr 1fr 1fr;gap:10px;",
                    EngineerInput {
                        label: "Ce", value: Some(c.snow.snow_ce),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            criteria.with_mut(|cr| cr.snow.snow_ce = v);
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Ct", value: Some(c.snow.snow_ct),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            criteria.with_mut(|cr| cr.snow.snow_ct = v);
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Is", value: Some(c.snow.snow_is),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            criteria.with_mut(|cr| cr.snow.snow_is = v);
                            bump_generation(generation);
                        },
                    }
                }
            }
        }
        Page { title: "Sheet",
            notices: rsx! {
                if let Some(e) = err.clone() {
                    Banner { tone: Tone::Bad, message: e }
                }
            },
            Pod { title: "Snow sheet",
                match sheet {
                    None => rsx! { EmptyState { message: "Enter snow values to see the sheet." } },
                    Some(s) => rsx! {
                        KeyValue { rows: vec![
                            ("Ground snow pg".into(), format!("{} psf", s.ground_snow_psf)),
                            ("Ce".into(), format!("{}", s.snow_ce)),
                            ("Ct".into(), format!("{}", s.snow_ct)),
                            ("Is".into(), format!("{}", s.snow_is)),
                            ("Flat-roof pf".into(), format!("{:.1} psf ({})", s.flat_roof_psf, s.flat_roof_source)),
                        ] }
                    },
                }
            }
        }
    }
}

#[component]
pub fn WindSiteCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    let mut criteria = save.criteria;
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || evaluate_wind_site(&criteria()));
    let sheet = preview().ok();
    let err = preview().err().map(|e| e.to_string());
    let c = criteria();
    let on_commit = move |_| save.save_now();

    rsx! {
        Page {
            title: "Wind (site)",
            subtitle: Some("Basic wind speed and exposure".into()),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { title: "Site wind",
                EngineerInput {
                    label: "Base wind speed", unit: "mph", value: Some(c.wind_site.wind_speed_mph),
                    on_value: move |v: Option<f64>| if let Some(v) = v {
                        criteria.with_mut(|cr| cr.wind_site.wind_speed_mph = v);
                        bump_generation(generation);
                    },
                }
                label { class: "field",
                    span { "Wind exposure" }
                    select {
                        value: "{c.wind_site.wind_exposure.id()}",
                        onchange: move |e| {
                            let v = e.value();
                            criteria.with_mut(|cr| cr.wind_site.wind_exposure = WindExposure::from_id(&v));
                            bump_generation(generation);
                        },
                        option { value: "B", "B" }
                        option { value: "C", "C" }
                        option { value: "D", "D" }
                    }
                }
            }
        }
        Page { title: "Sheet",
            notices: rsx! {
                if let Some(e) = err.clone() {
                    Banner { tone: Tone::Bad, message: e }
                }
            },
            Pod { title: "Wind site sheet",
                match sheet {
                    None => rsx! { EmptyState { message: "Enter wind values to see the sheet." } },
                    Some(s) => rsx! {
                        KeyValue { rows: vec![
                            ("Wind speed".into(), format!("{} mph", s.wind_speed_mph)),
                            ("Exposure".into(), s.wind_exposure.clone()),
                        ] }
                    },
                }
            }
        }
    }
}

#[component]
pub fn WindBuildingCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let on_commit = move |_| save.save_now();
    rsx! {
        Page {
            title: "Wind (building)",
            subtitle: Some("ASCE 7-22 directional procedure".into()),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
            },
            on_commit,
            {project_picker(save, scope)}
            Pod { title: "Building wind",
                EmptyState { message: "Directional procedure inputs will land here. Site wind is on Wind (site)." }
            }
        }
        Page { title: "Sheet",
            EmptyState { message: "No building wind sheet yet." }
        }
    }
}

#[component]
pub fn BuildingLoadsWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    let mut criteria = save.criteria;
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || evaluate_building_loads(&criteria()));
    let sheet = preview().ok();
    let c = criteria();
    let on_commit = move |_| save.save_now();

    rsx! {
        Page {
            title: "Building loads",
            subtitle: Some("Surfaces and Table 4.3-1 live loads".into()),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { title: "Building surfaces",
                Commands {
                    Button {
                        onclick: move |_| {
                            criteria.set(DesignCriteria::residential_preset());
                            bump_generation(generation);
                            save.save_now();
                        },
                        "Residential preset"
                    }
                    Button {
                        onclick: move |_| {
                            criteria.with_mut(|cr| {
                                let n = cr.surfaces.len() + 1;
                                cr.surfaces.push(BuildingSurface {
                                    id: format!("s{n}"),
                                    name: format!("Surface {n}"),
                                    kind: SurfaceKind::Floor,
                                    dead_psf: 0.0,
                                    occupancy: LiveLoadOccupancy::DwellingOther,
                                    live_override_psf: None,
                                    serves: None,
                                });
                            });
                            bump_generation(generation);
                            save.save_now();
                        },
                        "Add surface"
                    }
                }
                for (i, s) in c.surfaces.iter().enumerate() {
                    div {
                        key: "{s.id}",
                        style: "border:1px solid var(--line);border-radius:6px;padding:8px;margin-bottom:8px;",
                        label { class: "field",
                            span { "Name" }
                            input {
                                value: "{s.name}",
                                oninput: move |e| {
                                    let v = e.value();
                                    criteria.with_mut(|cr| {
                                        if let Some(surf) = cr.surfaces.get_mut(i) {
                                            surf.name = v;
                                        }
                                    });
                                    bump_generation(generation);
                                },
                            }
                        }
                        EngineerInput {
                            label: "Dead", unit: "psf", value: Some(s.dead_psf),
                            on_value: move |v: Option<f64>| if let Some(v) = v {
                                criteria.with_mut(|cr| {
                                    if let Some(surf) = cr.surfaces.get_mut(i) {
                                        surf.dead_psf = v;
                                    }
                                });
                                bump_generation(generation);
                            },
                        }
                        label { class: "field",
                            span { "Live load (Table 4.3-1)" }
                            select {
                                value: "{s.occupancy.id()}",
                                onchange: move |e| {
                                    let v = e.value();
                                    criteria.with_mut(|cr| {
                                        if let Some(surf) = cr.surfaces.get_mut(i) {
                                            surf.occupancy = LiveLoadOccupancy::from_id(&v);
                                            if surf.occupancy == LiveLoadOccupancy::Deck {
                                                surf.kind = SurfaceKind::Deck;
                                            }
                                        }
                                    });
                                    bump_generation(generation);
                                },
                                for occ in LiveLoadOccupancy::ALL {
                                    option { key: "{occ.id()}", value: "{occ.id()}", "{occ.label()}" }
                                }
                            }
                        }
                        Commands {
                            Button {
                                onclick: move |_| {
                                    criteria.with_mut(|cr| {
                                        if i < cr.surfaces.len() {
                                            cr.surfaces.remove(i);
                                        }
                                    });
                                    bump_generation(generation);
                                    save.save_now();
                                },
                                "Remove"
                            }
                        }
                    }
                }
            }
        }
        Page { title: "Sheet",
            Pod { title: "Building loads",
                match sheet {
                    None => rsx! { EmptyState { message: "Add surfaces to see live loads." } },
                    Some(s) if s.surfaces.is_empty() => rsx! { EmptyState { message: "No building surfaces yet." } },
                    Some(s) => rsx! {
                        for line in s.surfaces.iter() {
                            div { style: "margin-bottom:8px;",
                                strong { "{line.name}" }
                                span { class: "muted", " · {line.occupancy_label}" }
                                div { class: "muted",
                                    "D {line.dead_psf} psf · L {line.live_psf} psf ({line.live_source})"
                                    if let Some(g) = line.governing_roof_psf {
                                        " · governing roof {g} psf"
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}
