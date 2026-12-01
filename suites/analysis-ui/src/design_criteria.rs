//! Design criteria workbench: site and building surfaces on the left, sheet on the right.
//! Saves to the project's criteria node (not an analysis run).

use std::rc::Rc;

use dioxus::prelude::*;
use serde::Deserialize;
use ses_ports::client::ApiClient;
use ses_criteria::{
    BuildingSurface, DesignCriteria, DesignCriteriaResult, LiveLoadOccupancy, RiskCategory,
    SiteClass, SurfaceKind, WindExposure, evaluate_design_criteria,
};
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Button, Commands, EmptyState, KeyValue, Page, Pod, ProjectSelect, Tone, use_action,
    use_api, use_get_when, use_project_scope,
};
use suite_analysis::client;
use suite_analysis::dto::*;

use super::history::HistoryRestore;
use super::tree::{bump_analysis_tree, AnalysisTreeTick};

fn trim(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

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

#[component]
pub fn DesignCriteriaWorkbench() -> Element {
    let api = use_api();
    let action = use_action();
    let scope = use_project_scope();
    let tree_tick = try_use_context::<AnalysisTreeTick>().map(|t| t.0);
    let picked = use_signal(String::new);
    let mut criteria = use_signal(DesignCriteria::default);
    let mut revision = use_signal(|| 0u32);
    let mut seismic_stale = use_signal(|| false);
    let mut seeded = use_signal(|| None::<String>);
    let mut status = use_signal(String::new);
    let mut last_saved = use_signal(|| None::<DesignCriteria>);
    let mut focus_at = use_signal(|| None::<DesignCriteria>);
    let save_gen = use_signal(|| 0u64);

    let project_id = move || match scope {
        Some(id) => id(),
        None => picked(),
    };

    let loaded = use_get_when::<CriteriaDto>(move || {
        let id = project_id();
        (!id.is_empty()).then(|| client::project_criteria(id))
    });

    let site_head = use_get_when::<ProjectDetailHead>(move || {
        let id = project_id();
        (!id.is_empty()).then(|| format!("/api/project/projects/{id}"))
    });

    use_effect(move || {
        let id = project_id();
        if id.is_empty() || seeded() == Some(id.clone()) {
            return;
        }
        if let Some(Ok(Some(dto))) = &*loaded.read() {
            criteria.set(dto.criteria.clone());
            revision.set(dto.criteria.revision);
            last_saved.set(Some(dto.criteria.clone()));
            seeded.set(Some(id.clone()));
            seismic_stale.set(false);
            status.set("Saved".into());
        }
        if let Some(Ok(Some(head))) = &*site_head.read() {
            let line = head.project.site.one_line();
            criteria.with_mut(|c| {
                if c.site.address.trim().is_empty() && !line.is_empty() {
                    c.site.address = line;
                }
            });
        }
    });

    if let Some(HistoryRestore(mut restore)) = try_use_context::<HistoryRestore>() {
        use_effect(move || {
            let Some(entry) = restore() else {
                return;
            };
            if let Ok(parsed) = serde_json::from_value::<DesignCriteria>(entry.input.clone()) {
                // Load prior values for editing; keep the live revision for the next write.
                let live_rev = revision();
                let mut next = parsed;
                next.revision = live_rev;
                criteria.set(next.clone());
                last_saved.set(Some(next));
                status.set("Restored".into());
                seismic_stale.set(false);
            }
            restore.set(None);
        });
    }

    let persist: Rc<dyn Fn()> = {
        let api = api.clone();
        Rc::new(move || {
            persist_criteria(
                api.clone(),
                project_id(),
                criteria,
                revision,
                seeded,
                last_saved,
                status,
                save_gen,
                tree_tick,
            );
        })
    };

    let preview = evaluate_design_criteria(&criteria());

    let do_lookup = {
        let api = api.clone();
        move |_| {
            let project = project_id();
            let Ok(project_ref) = project.parse::<NodeRef>() else {
                return action.fail("Choose the project these criteria belong to.");
            };
            let api = api.clone();
            let c = criteria();
            let body = SeismicLookupRequest {
                address: c.site.address.clone(),
                risk_category: c.site.risk_category.id().to_string(),
                site_class: c.site.site_class.id().to_string(),
                latitude: c.site.latitude,
                longitude: c.site.longitude,
                matched_address: None,
            };
            let expected = revision();
            action.run({
                let mut criteria = criteria;
                let mut seismic_stale = seismic_stale;
                let mut revision = revision;
                let mut seeded = seeded;
                let mut last_saved = last_saved;
                let mut status = status;
                async move {
                    let resp = client::lookup_seismic(&api, &body).await?;
                    criteria.with_mut(|c| {
                        c.site.matched_address = resp.matched_address;
                        c.site.latitude = Some(resp.latitude);
                        c.site.longitude = Some(resp.longitude);
                        c.site.seismic = Some(resp.seismic);
                    });
                    seismic_stale.set(false);
                    status.set("Saving…".into());
                    let mut body_criteria = criteria();
                    body_criteria.revision = expected;
                    let save = SaveCriteria {
                        expected_revision: expected,
                        criteria: body_criteria,
                    };
                    let dto = client::save_criteria(&api, project_ref, &save).await?;
                    criteria.set(dto.criteria.clone());
                    revision.set(dto.criteria.revision);
                    last_saved.set(Some(dto.criteria.clone()));
                    seeded.set(Some(project_ref.to_string()));
                    status.set("Saved".into());
                    bump_analysis_tree(tree_tick);
                    Ok(())
                }
            });
        }
    };

    let c = criteria();
    let status_text = status();

    rsx! {
        div {
            class: "auto-save-shell",
            style: "display:contents",
            onfocusin: move |_| {
                focus_at.set(Some(criteria()));
            },
            onfocusout: {
                let persist = persist.clone();
                move |_| {
                let Some(before) = focus_at() else {
                    return;
                };
                let after = criteria();
                if before == after {
                    return;
                }
                persist();
            }},
        Page {
            title: "Design criteria",
            subtitle: Some(
                "Site seismic, wind, and snow, plus building live loads (ASCE 7-22)".to_string(),
            ),
            commands: rsx! {
                if !status_text.is_empty() {
                    span { class: "save-status", "{status_text} · rev {revision()}" }
                }
            },
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                if seismic_stale() {
                    Banner {
                        tone: Tone::Warn,
                        message: "Risk Category or site class changed — look up seismic again before relying on SDS / SD1.".to_string(),
                    }
                }
                {action.error()}
            },
            if scope.is_none() {
                Pod { title: "Project",
                    ProjectSelect { value: picked, active_only: true }
                }
            }
            Pod { title: "Site",
                label { class: "field",
                    span { "Address" }
                    input {
                        value: "{c.site.address}",
                        oninput: move |e| criteria.with_mut(|cr| cr.site.address = e.value()),
                    }
                }
                div { class: "row2", style: "display:grid;grid-template-columns:1fr 1fr;gap:10px;",
                    label { class: "field",
                        span { "Latitude" }
                        input {
                            inputmode: "decimal",
                            value: "{c.site.latitude.map(trim).unwrap_or_default()}",
                            onchange: move |e| {
                                let t = e.value();
                                criteria.with_mut(|cr| {
                                    cr.site.latitude = t.trim().parse().ok();
                                });
                                seismic_stale.set(true);
                            },
                        }
                    }
                    label { class: "field",
                        span { "Longitude" }
                        input {
                            inputmode: "decimal",
                            value: "{c.site.longitude.map(trim).unwrap_or_default()}",
                            onchange: move |e| {
                                let t = e.value();
                                criteria.with_mut(|cr| {
                                    cr.site.longitude = t.trim().parse().ok();
                                });
                                seismic_stale.set(true);
                            },
                        }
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
                                cr.site.snow_is = cr.site.risk_category.snow_importance();
                            });
                            seismic_stale.set(true);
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
                            seismic_stale.set(true);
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
                Commands {
                    Button {
                        busy: action.busy(),
                        onclick: do_lookup,
                        "Look up seismic (USGS)"
                    }
                }
                if let Some(s) = &c.site.seismic {
                    KeyValue { rows: vec![
                        ("Matched address".into(), c.site.matched_address.clone()),
                        ("SDS".into(), format!("{:.3} g", s.sds)),
                        ("SD1".into(), format!("{:.3} g", s.sd1)),
                        ("SDC".into(), s.sdc.clone()),
                        ("USGS date".into(), s.response_date.clone()),
                    ] }
                }
            }
            Pod { title: "Wind and snow",
                label { class: "field",
                    span { "Base wind speed (mph)" }
                    input {
                        inputmode: "decimal",
                        value: "{trim(c.site.wind_speed_mph)}",
                        onchange: move |e| {
                            if let Ok(v) = e.value().trim().parse::<f64>() {
                                criteria.with_mut(|cr| cr.site.wind_speed_mph = v);
                            }
                        },
                    }
                }
                label { class: "field",
                    span { "Wind exposure" }
                    select {
                        value: "{c.site.wind_exposure.id()}",
                        onchange: move |e| {
                            let v = e.value();
                            criteria.with_mut(|cr| cr.site.wind_exposure = WindExposure::from_id(&v));
                        },
                        option { value: "B", "B" }
                        option { value: "C", "C" }
                        option { value: "D", "D" }
                    }
                }
                label { class: "field",
                    span { "Ground snow pg (psf)" }
                    input {
                        inputmode: "decimal",
                        value: "{trim(c.site.ground_snow_psf)}",
                        onchange: move |e| {
                            if let Ok(v) = e.value().trim().parse::<f64>() {
                                criteria.with_mut(|cr| cr.site.ground_snow_psf = v);
                            }
                        },
                    }
                }
                div { class: "row2", style: "display:grid;grid-template-columns:1fr 1fr 1fr;gap:10px;",
                    label { class: "field",
                        span { "Ce" }
                        input {
                            inputmode: "decimal",
                            value: "{trim(c.site.snow_ce)}",
                            onchange: move |e| {
                                if let Ok(v) = e.value().trim().parse::<f64>() {
                                    criteria.with_mut(|cr| cr.site.snow_ce = v);
                                }
                            },
                        }
                    }
                    label { class: "field",
                        span { "Ct" }
                        input {
                            inputmode: "decimal",
                            value: "{trim(c.site.snow_ct)}",
                            onchange: move |e| {
                                if let Ok(v) = e.value().trim().parse::<f64>() {
                                    criteria.with_mut(|cr| cr.site.snow_ct = v);
                                }
                            },
                        }
                    }
                    label { class: "field",
                        span { "Is" }
                        input {
                            inputmode: "decimal",
                            value: "{trim(c.site.snow_is)}",
                            onchange: move |e| {
                                if let Ok(v) = e.value().trim().parse::<f64>() {
                                    criteria.with_mut(|cr| cr.site.snow_is = v);
                                }
                            },
                        }
                    }
                }
            }
            Pod { title: "Building surfaces",
                Commands {
                    Button {
                        onclick: {
                            let persist = persist.clone();
                            move |_| {
                            criteria.set(DesignCriteria::residential_preset());
                            persist();
                        }},
                        "Residential preset"
                    }
                    Button {
                        onclick: {
                            let persist = persist.clone();
                            move |_| {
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
                            persist();
                        }},
                        "Add surface"
                    }
                }
                for (i, s) in c.surfaces.iter().enumerate() {
                    div {
                        key: "{s.id}-{i}",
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
                                },
                            }
                        }
                        label { class: "field",
                            span { "Dead (psf)" }
                            input {
                                inputmode: "decimal",
                                value: "{trim(s.dead_psf)}",
                                onchange: move |e| {
                                    if let Ok(v) = e.value().trim().parse::<f64>() {
                                        criteria.with_mut(|cr| {
                                            if let Some(surf) = cr.surfaces.get_mut(i) {
                                                surf.dead_psf = v;
                                            }
                                        });
                                    }
                                },
                            }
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
                                },
                                for occ in LiveLoadOccupancy::ALL {
                                    option { key: "{occ.id()}", value: "{occ.id()}", "{occ.label()}" }
                                }
                            }
                        }
                        Commands {
                            Button {
                                onclick: {
                                    let persist = persist.clone();
                                    move |_| {
                                    criteria.with_mut(|cr| {
                                        if i < cr.surfaces.len() {
                                            cr.surfaces.remove(i);
                                        }
                                    });
                                    persist();
                                }},
                                "Remove"
                            }
                        }
                    }
                }
            }
        }
        Page { title: "Sheet",
            Pod { title: "Design criteria sheet",
                match preview {
                    Err(e) => rsx! { Banner { tone: Tone::Bad, message: e.to_string() } },
                    Ok(sheet) => rsx! { CriteriaSheetView { sheet } },
                }
            }
        }
        }
    }
}

fn persist_criteria(
    api: ApiClient,
    project: String,
    mut criteria: Signal<DesignCriteria>,
    mut revision: Signal<u32>,
    mut seeded: Signal<Option<String>>,
    mut last_saved: Signal<Option<DesignCriteria>>,
    mut status: Signal<String>,
    mut save_gen: Signal<u64>,
    tree_tick: Option<Signal<u64>>,
) {
    let Ok(project_ref) = project.parse::<NodeRef>() else {
        return;
    };
    let current = criteria();
    if last_saved.read().as_ref() == Some(&current) {
        return;
    }
    let ticket = {
        let g = save_gen() + 1;
        save_gen.set(g);
        g
    };
    status.set("Saving…".into());
    let mut body_criteria = current.clone();
    body_criteria.revision = revision();
    let body = SaveCriteria {
        expected_revision: revision(),
        criteria: body_criteria,
    };
    spawn(async move {
        match client::save_criteria(&api, project_ref, &body).await {
            Ok(dto) => {
                if *save_gen.peek() != ticket {
                    return;
                }
                criteria.set(dto.criteria.clone());
                revision.set(dto.criteria.revision);
                last_saved.set(Some(dto.criteria.clone()));
                seeded.set(Some(project_ref.to_string()));
                status.set("Saved".into());
                bump_analysis_tree(tree_tick);
            }
            Err(_) => {
                status.set("Save failed".into());
            }
        }
    });
}

#[component]
fn CriteriaSheetView(sheet: DesignCriteriaResult) -> Element {
    rsx! {
        KeyValue { rows: vec![
            ("Risk Category".into(), sheet.risk_category.clone()),
            ("Site class".into(), sheet.site_class.clone()),
            ("Address".into(), sheet.address.clone()),
            ("Wind".into(), format!("{} mph, exposure {}", sheet.wind_speed_mph, sheet.wind_exposure)),
            ("Ground snow".into(), format!("{} psf", sheet.ground_snow_psf)),
            ("Flat-roof snow pf".into(), format!("{:.1} psf ({})", sheet.flat_roof_psf, sheet.flat_roof_source)),
        ] }
        if let Some(s) = &sheet.seismic {
            h3 { style: "margin-top:14px", "Seismic" }
            KeyValue { rows: vec![
                ("SDS".into(), format!("{:.3} g", s.sds)),
                ("SD1".into(), format!("{:.3} g", s.sd1)),
                ("SDC".into(), s.sdc.clone()),
                ("SS".into(), format!("{:.3} g", s.ss)),
                ("S1".into(), format!("{:.3} g", s.s1)),
            ] }
        }
        h3 { style: "margin-top:14px", "Surfaces" }
        if sheet.surfaces.is_empty() {
            EmptyState { message: "No building surfaces yet." }
        }
        for s in sheet.surfaces.iter() {
            div { style: "margin-bottom:8px;",
                strong { "{s.name}" }
                span { class: "muted", " · {s.occupancy_label}" }
                div { class: "muted",
                    "D {s.dead_psf} psf · L {s.live_psf} psf ({s.live_source})"
                    if let Some(g) = s.governing_roof_psf {
                        " · governing roof {g} psf"
                    }
                }
            }
        }
        h3 { style: "margin-top:14px", "Assumptions" }
        ul { class: "muted assumptions",
            for a in sheet.assumptions.iter() {
                li { "{a}" }
            }
        }
    }
}
