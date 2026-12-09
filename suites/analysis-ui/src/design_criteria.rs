//! Design-criteria screens: one Site criteria sheet (pods for location,
//! snow, wind, seismic, soil, rain and ice, materials) and the building
//! sheets (roof snow, wind, building loads).
//! All share one project criteria store via [`super::criteria_save`].

use dioxus::prelude::*;
use serde::Deserialize;
use ses_calc_ui::SketchView;
use ses_criteria::{
    Adoption, BuildingSurface, DesignCriteria, LiveLoadOccupancy, LoadType, RiskCategory, SheetPod,
    SiteClass, SoilSource, SurfaceKind, SurfaceLoad, WindExposure, apply_presumptive_soil,
    evaluate_building_loads, evaluate_site_sheet, evaluate_snow, soil_class_label,
};
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Button, Commands, EmptyState, EngineerInput, Inputs, Page, Pod, ProjectSelect, Tone,
    Wide, bump_generation, use_action, use_api, use_get_when, use_page_generation,
    use_project_scope, use_sheet,
};
use suite_analysis::client;
use suite_analysis::dto::*;

use super::criteria_save::{ProjectCriteriaSave, use_project_criteria};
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

pub(super) fn status_commands(save: ProjectCriteriaSave) -> Element {
    save.status_bar()
}

pub(super) fn project_picker(
    save: ProjectCriteriaSave,
    scope: Option<ReadSignal<String>>,
) -> Element {
    if scope.is_some() {
        return rsx! {};
    }
    rsx! {
        Pod { collapsible: true, stack: true, title: "Project",
            ProjectSelect { value: save.picked, active_only: true }
        }
    }
}

pub(super) fn use_history_restore(save: ProjectCriteriaSave, generation: Signal<u64>) {
    if let Some(HistoryRestore(mut restore)) = try_use_context::<HistoryRestore>() {
        use_effect(move || {
            let Some(entry) = restore() else {
                return;
            };
            // Only a criteria revision may replace the criteria. A calc's
            // history entry on the same page parses as DesignCriteria too
            // (every field has a default) and would wipe the site.
            let is_criteria = entry.input.get("site").is_some_and(|v| v.is_object());
            if is_criteria {
                if let Ok(parsed) = serde_json::from_value::<DesignCriteria>(entry.input.clone()) {
                    save.set(parsed);
                    bump_generation(generation);
                }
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

pub(super) const SHEET_CSS: &str = r#"
.sheet-pod table { width: 100%; border-collapse: collapse; font-size: 13px; }
.sheet-pod td { padding: 4px 8px; border-bottom: 1px solid var(--line, #ddd); vertical-align: top; }
.sheet-pod td.sym { width: 64px; font-style: italic; }
.sheet-pod td.val { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; font-weight: 600; }
.sheet-pod td.src { color: var(--muted, #666); }
.sheet-pod .cite { white-space: nowrap; }
.sheet-pod .verify { color: var(--warn, #a60); font-weight: 600; margin-left: 4px; }
.sheet-pod .notes { margin: 6px 0 0; padding-left: 18px; color: var(--muted, #666); font-size: 12px; }
.snow-views { display: flex; flex-direction: column; gap: 12px; }
.snow-views figure { margin: 0; }
.snow-views figcaption { font-size: 12px; color: var(--muted, #666); margin-bottom: 4px; }
"#;

/// One sheet pod: symbol, what it is, value, where it came from and the
/// provision it cites. A cite still marked `?` in the library says verify.
#[component]
pub fn SheetPodView(pod: SheetPod) -> Element {
    rsx! {
        Wide {
        div { class: "sheet-pod",
            table {
                tbody {
                    for line in pod.lines.iter() {
                        tr { key: "{line.key}",
                            td { class: "sym", "{line.symbol}" }
                            td { "{line.label}" }
                            td { class: "val", "{line.display()}" }
                            td { class: "src",
                                "{line.source}"
                                if let Some(c) = &line.cite {
                                    span { class: "cite", " · {c.label()}" }
                                    if c.verify {
                                        span { class: "verify", title: "This item is still marked ? in the code library: check it against the printed code.", "verify" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !pod.notes.is_empty() {
                ul { class: "notes",
                    for n in pod.notes.iter() {
                        li { "{n}" }
                    }
                }
            }
        }
        }
    }
}

/// Set Is from the adopted edition's table when it has one (ASCE 7-16).
fn sync_snow_is(c: &mut DesignCriteria) {
    if let Ok(is) = c
        .frame()
        .lookup("ASCE 7", "Is", &[c.site.risk_category.id()])
    {
        c.snow.snow_is = is.value;
    }
}

/// The site sheet: one sheet, one pod per hazard and the ground.
#[component]
pub fn SiteCriteriaWorkbench() -> Element {
    let api = use_api();
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();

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
    // Fill an empty address from the project once the criteria have loaded.
    use_effect(move || {
        let address_empty = save.criteria().site.address.trim().is_empty();
        if let Some(Ok(Some(head))) = &*site_head.read() {
            let site = &head.project.site;
            let line = site.one_line();
            if save.loaded() && address_empty && !line.is_empty() {
                save.edit(|c| {
                    c.site.address = line.clone();
                });
            }
        }
    });

    use_history_restore(save, generation);

    // The last fill of site data from the coordinates, for the exposure
    // being edited (K1 depends on it).
    // A memo, so typing elsewhere on the sheet does not fetch again.
    let exposure = use_memo(move || save.criteria().wind_site.wind_exposure.id());
    let site_data = use_get_when::<SiteDataDto>(move || {
        let id = project_id();
        (!id.is_empty()).then(|| client::site_data(id, exposure()))
    });
    let data_sheet: Option<ses_criteria::SiteDataSheet> = match &*site_data.read() {
        Some(Ok(Some(d))) => d.sheet.clone(),
        _ => None,
    };

    let preview = use_sheet(generation, move || evaluate_site_sheet(&save.criteria()));
    let c_now = save.criteria();
    let proposals = data_sheet
        .as_ref()
        .map(|d| super::site_data_view::live_proposals(d, &c_now))
        .unwrap_or_default();
    let sheet = preview().ok().map(|mut s| {
        ses_criteria::site_data::mark_sources(&mut s, &proposals);
        s
    });
    let err = preview().err().map(|e| e.to_string());
    let c = save.criteria();
    let frame = c.frame();
    let uses_w2 = !frame.defines("ASCE 7", "snow.is");
    let soil_rows = frame.lookup_rows("IBC", "qa");
    let on_commit = move |_| save.save_now();

    let do_lookup = {
        let api = api.clone();
        move |_| {
            let project = save.project_id();
            let Ok(_project_ref) = project.parse::<NodeRef>() else {
                return action.fail("Choose the project these criteria belong to.");
            };
            let site = save.criteria();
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
                    save.edit(|cr| {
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

    let do_fill = {
        let api = api.clone();
        move |_| {
            let project = save.project_id();
            if project.parse::<NodeRef>().is_err() {
                return action.fail("Choose the project these criteria belong to.");
            }
            let c = save.criteria();
            let body = SiteFillRequest {
                address: c.site.address.clone(),
                latitude: c.site.latitude,
                longitude: c.site.longitude,
            };
            if body.address.trim().is_empty()
                && (body.latitude.is_none() || body.longitude.is_none())
            {
                return action.fail("Enter an address, or latitude and longitude.");
            }
            let exposure = c.wind_site.wind_exposure.id().to_string();
            action.run({
                let api = api.clone();
                async move {
                    client::fill_site_data(&api, &project, &exposure, &body).await?;
                    ses_ui::reload(site_data);
                    Ok(())
                }
            });
        }
    };
    let on_accept = move |picked: Vec<(String, f64)>| {
        save.edit(|cr| {
            for (key, value) in &picked {
                ses_criteria::site_data::accept(cr, key, *value);
            }
        });
        bump_generation(generation);
        save.save_now();
    };

    let num = move |f: fn(&mut DesignCriteria, f64)| {
        move |v: Option<f64>| {
            if let Some(v) = v {
                save.edit(|cr| f(cr, v));
                bump_generation(generation);
            }
        }
    };
    let opt = move |f: fn(&mut DesignCriteria, Option<f64>)| {
        move |v: Option<f64>| {
            save.edit(|cr| f(cr, v));
            bump_generation(generation);
        }
    };

    let project_state = match &*site_head.read() {
        Some(Ok(Some(head))) => Some(head.project.site.state.clone()),
        _ => None,
    };
    let utah = ses_criteria::site_is_utah(
        &c.site.address,
        &c.site.matched_address,
        project_state.as_deref(),
    );
    let site_subtitle = if utah {
        format!(
            "Values for the building site · {} · Utah amendments",
            c.adoption.base().label()
        )
    } else {
        format!(
            "Values for the building site · {}",
            c.adoption.base().label()
        )
    };

    rsx! {
        style { {SHEET_CSS} }
        Page {
            title: "Site criteria",
            subtitle: Some(site_subtitle),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { collapsible: true, stack: true, title: "Location and code",
                label { class: "field",
                    span { "Adopted code" }
                    select {
                        value: "{c.adoption.base().id()}",
                        onchange: move |e| {
                            let v = e.value();
                            save.edit(|cr| {
                                cr.adoption = Adoption::from_id(&v);
                                sync_snow_is(cr);
                            });
                            bump_generation(generation);
                        },
                        for a in Adoption::ALL {
                            option { value: "{a.id()}", "{a.label()}" }
                        }
                    }
                }
                if utah {
                    p { class: "muted",
                        "Utah Chapter 16 amendments apply (site in Utah)."
                    }
                }
                label { class: "field",
                    span { "Address" }
                    input {
                        value: "{c.site.address}",
                        oninput: move |e| {
                            let v = e.value();
                            save.edit(|cr| {
                                cr.site.address = v;
                            });
                            bump_generation(generation);
                        },
                    }
                }
                Inputs {
                    EngineerInput { label: "Latitude", value: c.site.latitude, optional: true,
                        on_value: opt(|cr, v| cr.site.latitude = v) }
                    EngineerInput { label: "Longitude", value: c.site.longitude, optional: true,
                        on_value: opt(|cr, v| cr.site.longitude = v) }
                    EngineerInput { label: "Ground elevation", unit: "ft", value: c.site.elevation_ft, optional: true,
                        summary: "Sets the wind ground elevation factor Ke.",
                        on_value: opt(|cr, v| cr.site.elevation_ft = v) }
                }
                Inputs {
                    label { class: "field",
                        span { "Risk Category" }
                        select {
                            value: "{c.site.risk_category.id()}",
                            onchange: move |e| {
                                let v = e.value();
                                save.edit(|cr| {
                                    cr.site.risk_category = RiskCategory::from_id(&v);
                                    sync_snow_is(cr);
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
                                save.edit(|cr| cr.site.site_class = SiteClass::from_id(&v));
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
            Pod { collapsible: true, stack: true, title: "From the site coordinates",
                p { class: "muted", "Ground elevation (USGS) and the topographic factor Kzt from the terrain around the site (USGS 3DEP), as proposals to accept. Uses latitude and longitude when entered, otherwise the address. Takes up to half a minute." }
                Commands {
                    Button { busy: action.busy(), onclick: do_fill, "Fill from coordinates" }
                }
                if let Some(d) = data_sheet.clone() {
                    super::site_data_view::SiteDataPanel { sheet: d, proposals: proposals.clone(), on_accept }
                }
            }
            Pod { collapsible: true, stack: true, title: "Snow",
                Inputs {
                    EngineerInput { label: "Ground snow pg", unit: "psf", value: Some(c.snow.ground_snow_psf),
                        summary: if uses_w2 { "Risk-targeted: read it for this Risk Category from the ASCE Hazard Tool.".to_string() } else { String::new() },
                        on_value: num(|cr, v| cr.snow.ground_snow_psf = v) }
                    if uses_w2 {
                        EngineerInput { label: "Winter wind parameter W2", value: c.snow.winter_wind_w2, optional: true,
                            summary: "From the ASCE Hazard Tool; drift heights use it.",
                            on_value: opt(|cr, v| cr.snow.winter_wind_w2 = v) }
                    }
                }
            }
            Pod { collapsible: true, stack: true, title: "Wind",
                Inputs {
                    EngineerInput { label: "Basic wind speed V", unit: "mph", value: Some(c.wind_site.wind_speed_mph),
                        on_value: num(|cr, v| cr.wind_site.wind_speed_mph = v) }
                    label { class: "field",
                        span { "Exposure category" }
                        select {
                            value: "{c.wind_site.wind_exposure.id()}",
                            onchange: move |e| {
                                let v = e.value();
                                save.edit(|cr| cr.wind_site.wind_exposure = WindExposure::from_id(&v));
                                bump_generation(generation);
                            },
                            option { value: "B", "B" }
                            option { value: "C", "C" }
                            option { value: "D", "D" }
                        }
                    }
                    EngineerInput { label: "Topographic factor Kzt", value: Some(c.wind_site.kzt),
                        summary: "1.0 unless the site is on a hill, ridge or escarpment. Fill from coordinates proposes it from the terrain.",
                        on_value: num(|cr, v| cr.wind_site.kzt = v) }
                }
            }
            Pod { collapsible: true, stack: true, title: "Seismic",
                p { class: "muted", "Design values come from the USGS service for the address, Risk Category and site class above, and are frozen on save." }
                Commands {
                    Button { busy: action.busy(), onclick: do_lookup, "Look up seismic (USGS)" }
                }
            }
            Pod { collapsible: true, stack: true, title: "Soil",
                Inputs {
                    label { class: "field",
                        span { "Values from" }
                        select {
                            value: "{c.soil.source.id()}",
                            onchange: move |e| {
                                let v = e.value();
                                save.edit(|cr| {
                                    cr.soil.source = SoilSource::from_id(&v);
                                    let f = cr.frame();
                                    apply_presumptive_soil(cr, &f);
                                });
                                bump_generation(generation);
                            },
                            option { value: "presumptive", "IBC presumptive values" }
                            option { value: "geotech", "Geotechnical report" }
                        }
                    }
                    if c.soil.source == SoilSource::Presumptive {
                        label { class: "field",
                            span { "Material class (IBC Table 1806.2)" }
                            select {
                                value: "{c.soil.presumptive_class}",
                                onchange: move |e| {
                                    let v = e.value();
                                    save.edit(|cr| {
                                        cr.soil.presumptive_class = v;
                                        let f = cr.frame();
                                        apply_presumptive_soil(cr, &f);
                                    });
                                    bump_generation(generation);
                                },
                                for row in soil_rows.iter() {
                                    option { value: "{row}", "{soil_class_label(row)}" }
                                }
                            }
                        }
                    } else {
                        label { class: "field",
                            span { "Report" }
                            input {
                                value: "{c.soil.report}",
                                placeholder: "Firm, report number, date",
                                oninput: move |e| {
                                    save.edit(|cr| cr.soil.report = e.value());
                                    bump_generation(generation);
                                },
                            }
                        }
                    }
                }
                Inputs {
                    EngineerInput { label: "Allowable bearing", unit: "psf", value: Some(c.materials.soil_bearing_psf),
                        on_value: num(|cr, v| cr.materials.soil_bearing_psf = v) }
                    EngineerInput { label: "Lateral bearing", unit: "pcf", value: c.soil.lateral_bearing_pcf, optional: true,
                        placeholder: "table value", on_value: opt(|cr, v| cr.soil.lateral_bearing_pcf = v) }
                    EngineerInput { label: "Friction coefficient", value: c.soil.friction, optional: true,
                        placeholder: "table value", on_value: opt(|cr, v| cr.soil.friction = v) }
                    EngineerInput { label: "Active EFP", unit: "pcf", value: c.soil.active_efp_pcf, optional: true,
                        on_value: opt(|cr, v| cr.soil.active_efp_pcf = v) }
                    EngineerInput { label: "At-rest EFP", unit: "pcf", value: c.soil.at_rest_efp_pcf, optional: true,
                        on_value: opt(|cr, v| cr.soil.at_rest_efp_pcf = v) }
                    EngineerInput { label: "Passive EFP", unit: "pcf", value: c.soil.passive_efp_pcf, optional: true,
                        on_value: opt(|cr, v| cr.soil.passive_efp_pcf = v) }
                    EngineerInput { label: "Soil unit weight", unit: "pcf", value: c.soil.unit_weight_pcf, optional: true,
                        on_value: opt(|cr, v| cr.soil.unit_weight_pcf = v) }
                    EngineerInput { label: "Frost depth", unit: "in", value: c.soil.frost_depth_in, optional: true,
                        on_value: opt(|cr, v| cr.soil.frost_depth_in = v) }
                    label { class: "field",
                        span { "Expansive soil" }
                        input {
                            r#type: "checkbox",
                            checked: c.soil.expansive,
                            onchange: move |e| {
                                save.edit(|cr| cr.soil.expansive = e.checked());
                                bump_generation(generation);
                            },
                        }
                    }
                }
            }
            Pod { collapsible: true, stack: true, title: "Rain and ice",
                Inputs {
                    EngineerInput { label: "Rainfall intensity (15 min)", unit: "in/h", value: c.rain_ice.rain_intensity_in_hr, optional: true,
                        on_value: opt(|cr, v| cr.rain_ice.rain_intensity_in_hr = v) }
                    EngineerInput { label: "Ice thickness", unit: "in", value: c.rain_ice.ice_thickness_in, optional: true,
                        on_value: opt(|cr, v| cr.rain_ice.ice_thickness_in = v) }
                    EngineerInput { label: "Wind with ice", unit: "mph", value: c.rain_ice.ice_wind_mph, optional: true,
                        on_value: opt(|cr, v| cr.rain_ice.ice_wind_mph = v) }
                }
            }
            Pod { collapsible: true, stack: true, title: "Materials (shared with every calculator)",
                Inputs {
                    EngineerInput { label: "Concrete f′c", unit: "psi", value: Some(c.materials.concrete_fc_psi),
                        summary: "Office default 2500 psi for everything unless the project calls for more.",
                        on_value: num(|cr, v| cr.materials.concrete_fc_psi = v) }
                    EngineerInput { label: "Reinforcement fy", unit: "psi", value: Some(c.materials.rebar_fy_psi),
                        on_value: num(|cr, v| cr.materials.rebar_fy_psi = v) }
                }
            }
        }
        Page { title: "Sheet",
            notices: rsx! {
                if let Some(e) = err.clone() {
                    Banner { tone: Tone::Bad, message: e }
                }
            },
            match sheet {
                None => rsx! { EmptyState { message: "Enter site values to see the sheet." } },
                Some(s) => rsx! {
                    for pod in s.pods.iter().cloned() {
                        Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod }
                        }
                    }
                    Pod { collapsible: true, stack: true, title: "Assumptions",
                        ul { class: "muted assumptions",
                            for a in s.assumptions.iter() {
                                li { "{a}" }
                            }
                        }
                    }
                },
            }
        }
    }
}

/// Roof snow (a building sheet): factors and the flat-roof snow in the
/// adopted edition, then per roof and per step (from Building geometry)
/// balanced, unbalanced, drift and sliding snow, with sections.
#[component]
pub fn SnowCriteriaWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || evaluate_snow(&save.criteria()));
    let sheet = preview().ok();
    let err = preview().err().map(|e| e.to_string());
    let c = save.criteria();
    let uses_is = c.frame().defines("ASCE 7", "snow.is");
    let asce = c.frame().edition_id("ASCE 7");
    let on_commit = move |_| save.save_now();

    rsx! {
        style { {SHEET_CSS} }
        Page {
            title: "Roof snow",
            subtitle: Some(format!("{asce} roof snow from the site's pg {} psf and the building geometry", c.snow.ground_snow_psf)),
            commands: status_commands(save),
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            Pod { collapsible: true, stack: true, title: "Roof factors",
                p { class: "muted", "Ground snow pg and Risk Category are on the Site criteria sheet." }
                Inputs {
                    EngineerInput {
                        label: "Exposure factor Ce", value: Some(c.snow.snow_ce),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            save.edit(|cr| cr.snow.snow_ce = v);
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Thermal factor Ct", value: Some(c.snow.snow_ct),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            save.edit(|cr| cr.snow.snow_ct = v);
                            bump_generation(generation);
                        },
                    }
                    if uses_is {
                        EngineerInput {
                            label: "Importance factor Is", value: Some(c.snow.snow_is),
                            on_value: move |v: Option<f64>| if let Some(v) = v {
                                save.edit(|cr| cr.snow.snow_is = v);
                                bump_generation(generation);
                            },
                        }
                    }
                    EngineerInput {
                        label: "Flat roof snow (override)", unit: "psf", value: c.snow.flat_roof_snow_psf, optional: true,
                        placeholder: "computed",
                        on_value: move |v: Option<f64>| {
                            save.edit(|cr| cr.snow.flat_roof_snow_psf = v);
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
            match sheet {
                None => rsx! { EmptyState { message: "Enter snow values to see the sheet." } },
                Some(s) => rsx! {
                    Pod { collapsible: true, stack: true, title: "Roof snow",
                        SheetPodView { pod: SheetPod { id: "roof_snow".into(), title: "Roof snow".into(), lines: s.lines.clone(), notes: vec![] } }
                    }
                    if !s.views.is_empty() {
                        Pod { collapsible: true, stack: true, title: "Snow on the building",
                            Wide {
                            div { class: "snow-views",
                                for v in s.views.iter() {
                                    figure { key: "{v.id}",
                                        figcaption { "{v.title}" }
                                        SketchView { sketch: v.sketch.clone(), on_pick: move |_: String| {} }
                                    }
                                }
                            }
                            }
                        }
                    }
                    for pod in s.pods.iter() {
                        Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod: pod.clone() }
                        }
                    }
                    Pod { collapsible: true, stack: true, title: "Assumptions",
                        ul { class: "muted assumptions",
                            for a in s.assumptions.iter() {
                                li { "{a}" }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[component]
pub fn BuildingLoadsWorkbench() -> Element {
    let scope = use_project_scope();
    let save = use_project_criteria();
    let action = use_action();
    let generation = use_page_generation();
    use_history_restore(save, generation);
    let preview = use_sheet(generation, move || {
        evaluate_building_loads(&save.criteria())
    });
    let sheet = preview().ok();
    let c = save.criteria();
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
            Pod { collapsible: true, stack: true, title: "Building surfaces",
                Commands {
                    Button {
                        // Replaces the surfaces only. It used to replace the
                        // whole criteria, which wiped site, seismic and snow.
                        onclick: move |_| {
                            save.edit(|cr| cr.use_residential_surfaces());
                            bump_generation(generation);
                            save.save_now();
                        },
                        "Residential surfaces"
                    }
                    Button {
                        onclick: move |_| {
                            save.edit(|cr| {
                                let n = cr.surfaces.len() + 1;
                                cr.surfaces.push(BuildingSurface {
                                    id: format!("s{n}"),
                                    name: format!("Surface {n}"),
                                    kind: SurfaceKind::Floor,
                                    dead_psf: 0.0,
                                    occupancy: LiveLoadOccupancy::DwellingOther,
                                    live_override_psf: None,
                                    serves: None,
                                    loads: None,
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
                                    save.edit(|cr| {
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
                                save.edit(|cr| {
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
                                    save.edit(|cr| {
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
                        label { class: "field",
                            span { "Kind" }
                            select {
                                value: "{s.kind.id()}",
                                onchange: move |e| {
                                    let v = e.value();
                                    save.edit(|cr| {
                                        if let Some(surf) = cr.surfaces.get_mut(i) {
                                            surf.kind = SurfaceKind::from_id(&v);
                                            if surf.kind == SurfaceKind::Wall {
                                                surf.occupancy = LiveLoadOccupancy::NoLive;
                                            }
                                        }
                                    });
                                    bump_generation(generation);
                                },
                                for k in SurfaceKind::ALL {
                                    option { key: "{k.id()}", value: "{k.id()}", "{k.label()}" }
                                }
                            }
                        }
                        {surface_loads(save, generation, i, s.clone(), c.clone())}
                        Commands {
                            Button {
                                onclick: move |_| {
                                    save.edit(|cr| {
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
            Pod { collapsible: true, stack: true, title: "Building loads",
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
                                for l in line.loads.iter() {
                                    div { class: "muted", key: "{l.symbol}",
                                        match l.psf {
                                            Some(v) => rsx! { "{l.symbol} {l.label}: {v:.1} psf ({l.source})" },
                                            None => rsx! { "{l.symbol} {l.label}: — ({l.source})" },
                                        }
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

/// The extra loads on one surface (snow, ice, rain on a roof; wind and
/// seismic on a wall...): add, remove, enter a value or leave it derived.
fn surface_loads(
    save: ProjectCriteriaSave,
    generation: Signal<u64>,
    i: usize,
    surface: BuildingSurface,
    c: DesignCriteria,
) -> Element {
    let loads = surface.extra_loads();
    let missing: Vec<LoadType> = LoadType::EXTRA
        .into_iter()
        .filter(|t| !loads.iter().any(|l| l.load == *t))
        .collect();
    // Edit the surface's own list (the kind's defaults become explicit on
    // the first change).
    let change = move |f: Box<dyn FnOnce(&mut Vec<SurfaceLoad>)>| {
        save.edit(|cr| {
            if let Some(surf) = cr.surfaces.get_mut(i) {
                let mut list = surf.extra_loads();
                f(&mut list);
                surf.loads = Some(list);
            }
        });
        bump_generation(generation);
    };
    rsx! {
        div { style: "margin:6px 0 4px;",
            span { class: "muted", "Other loads" }
            for (j, l) in loads.iter().cloned().enumerate() {
                {
                    let (derived, source) = ses_criteria::loads::resolve(&surface, &SurfaceLoad { psf: None, ..l.clone() }, &c);
                    let placeholder = derived.map(|v| format!("{v:.1} (derived)")).unwrap_or_else(|| "enter".into());
                    rsx! {
                        div { key: "{l.load.id()}", style: "display:flex;gap:6px;align-items:end;",
                            div { style: "flex:1;",
                                EngineerInput {
                                    label: format!("{} ({})", l.load.label(), l.load.symbol()),
                                    unit: "psf",
                                    value: l.psf,
                                    optional: true,
                                    placeholder,
                                    summary: source,
                                    on_value: move |v: Option<f64>| change(Box::new(move |list| {
                                        if let Some(x) = list.get_mut(j) {
                                            x.psf = v;
                                        }
                                    })),
                                }
                            }
                            Button {
                                onclick: move |_| change(Box::new(move |list| {
                                    if j < list.len() {
                                        list.remove(j);
                                    }
                                })),
                                "×"
                            }
                        }
                    }
                }
            }
            if !missing.is_empty() {
                select {
                    value: "",
                    onchange: move |e| {
                        if let Some(t) = LoadType::from_id(&e.value()) {
                            change(Box::new(move |list| list.push(SurfaceLoad::derived(t))));
                        }
                    },
                    option { value: "", "Add load…" }
                    for t in missing.iter() {
                        option { key: "{t.id()}", value: "{t.id()}", "{t.label()} ({t.symbol()})" }
                    }
                }
            }
        }
    }
}
