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
    Banner, Button, Choice, Citation, Commands, EmptyState, EngineerInput, Inputs, Page, Pod, ProjectSelect, Tone,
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

/// The adopted code editions, with what each brings.
fn adoption_choices() -> Vec<Choice> {
    Adoption::ALL
        .iter()
        .map(|a| {
            let about = match a {
                Adoption::Ibc2021 => "IBC 2021 and the standards it references: loads from ASCE 7-16.",
                _ => "IBC 2024 and the standards it references: loads from ASCE 7-22 (risk-targeted snow, new site classes).",
            };
            Choice::new(a.id(), a.label()).about(about)
        })
        .collect()
}

/// The adoption ids as the criteria record stores them (the server tries
/// each to see what moves).
fn adoption_serde_choices() -> Vec<Choice> {
    Adoption::ALL
        .iter()
        .filter_map(|a| serde_json::to_value(a).ok()?.as_str().map(Choice::plain))
        .collect()
}

/// ASCE 7 Table 1.5-1, in a line each.
pub(super) fn risk_choices() -> Vec<Choice> {
    vec![
        Choice::new("I", "I").about("Low risk to human life if it fails: agricultural buildings, minor storage."),
        Choice::new("II", "II").about("Every building not in I, III or IV: most houses, offices, shops."),
        Choice::new("III", "III").about("Substantial risk to life or large economic impact: assembly over 300 people, schools, jails, utilities not in IV."),
        Choice::new("IV", "IV").about("Essential facilities: hospitals, fire, police and rescue stations, emergency shelters, and buildings with hazardous contents."),
    ]
}

/// Table 4.3-1 rows a surface may be, with the load each gives.
fn occupancy_choices() -> Vec<Choice> {
    LiveLoadOccupancy::ALL
        .iter()
        .map(|o| {
            let mut about = match o.table_live_psf() {
                Some(psf) => format!("Lo = {} psf.", ses_ui::format_number(psf)),
                None => "1.5 times the live load of the area it serves, up to 100 psf (Table 4.3-1, balconies and decks).".to_string(),
            };
            if let Some(n) = o.concentrated_note() {
                about.push_str(&format!(" Also {n}."));
            }
            Choice::new(o.id(), o.label()).about(about)
        })
        .collect()
}

/// The occupancy ids as the criteria record stores them.
fn occupancy_serde_choices() -> Vec<Choice> {
    LiveLoadOccupancy::ALL
        .iter()
        .filter_map(|o| serde_json::to_value(o).ok()?.as_str().map(Choice::plain))
        .collect()
}

/// ASCE 7-22 Table 20.2-1 site classes.
fn site_class_choices() -> Vec<Choice> {
    vec![
        Choice::new("Default", "Default (C/CD/D envelope)").about("Soil not known: the most critical of site classes C, CD and D is used (11.4.3)."),
        Choice::new("A", "A").about("Hard rock."),
        Choice::new("B", "B").about("Medium hard rock."),
        Choice::new("BC", "BC").about("Soft rock."),
        Choice::new("C", "C").about("Very dense sand or hard clay."),
        Choice::new("CD", "CD").about("Dense sand or very stiff clay."),
        Choice::new("D", "D").about("Medium dense sand or stiff clay."),
        Choice::new("DE", "DE").about("Loose sand or medium stiff clay."),
        Choice::new("E", "E").about("Very loose sand or soft clay."),
        Choice::new("F", "F (geotech required)").about("Liquefiable, sensitive or organic soils: needs a site response analysis (Ch. 21)."),
    ]
}

/// ASCE 7 26.7.3 exposure categories.
fn exposure_choices() -> Vec<Choice> {
    vec![
        Choice::new("B", "B").about("Urban and suburban areas, wooded areas, or other terrain with many closely spaced obstructions the size of houses or larger."),
        Choice::new("C", "C").about("Open terrain with scattered obstructions, generally under 30 ft high, and every site that is not B or D."),
        Choice::new("D", "D").about("Flat, unobstructed areas and water surfaces: mud flats, salt flats, unbroken ice, shorelines."),
    ]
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
.sheet-pod .on { color: var(--muted, #666); font-size: 11px; margin-top: 2px; }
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
                            td { "{line.label}"
                                if !line.on_label.is_empty() {
                                    div { class: "on", title: "The building parts this value acts on (graph links)", "on {line.on_label}" }
                                }
                            }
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
    let soil_choices: Vec<Choice> = soil_rows
        .iter()
        .map(|row| Choice::new(row.clone(), soil_class_label(row)))
        .collect();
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
                EngineerInput {
                    label: "Adopted code",
                    choice: Some(c.adoption.base().id().to_string()),
                    choices: adoption_choices(),
                    summary: "The building code edition the project is designed under. It picks the edition of every referenced standard the sheets cite. Utah amendments attach from the site address.",
                    uses: save.uses_choice("/adoption", &adoption_serde_choices()),
                    on_choice: move |v: String| {
                        save.edit(|cr| {
                            cr.adoption = Adoption::from_id(&v);
                            sync_snow_is(cr);
                        });
                        bump_generation(generation);
                    },
                }
                if utah {
                    p { class: "muted",
                        "Utah Chapter 16 amendments apply (site in Utah)."
                    }
                }
                EngineerInput {
                    label: "Address",
                    text: c.site.address.clone(),
                    on_text: move |v: String| {
                        save.edit(|cr| {
                            cr.site.address = v;
                        });
                        bump_generation(generation);
                    },
                }
                Inputs {
                    EngineerInput { label: "Latitude", value: c.site.latitude, optional: true,
                        on_value: opt(|cr, v| cr.site.latitude = v) }
                    EngineerInput { label: "Longitude", value: c.site.longitude, optional: true,
                        on_value: opt(|cr, v| cr.site.longitude = v) }
                    EngineerInput { label: "Ground elevation", unit: "ft", value: c.site.elevation_ft, optional: true,
                        summary: "Sets the wind ground elevation factor Ke.",
                        uses: save.uses("/site/elevation_ft"),
                        on_value: opt(|cr, v| cr.site.elevation_ft = v) }
                }
                Inputs {
                    EngineerInput {
                        label: "Risk Category",
                        choice: Some(c.site.risk_category.id().to_string()),
                        choices: risk_choices(),
                        summary: "How much is at risk if the building fails. It sets the importance factors (snow, seismic), the wind speed map and the seismic design category.",
                        refs: vec![Citation::new("IBC", "1604.5", "Risk category"), Citation::new("ASCE 7", "Table 1.5-1", "Risk category of buildings")],
                        uses: save.uses_choice("/site/risk_category", &risk_choices()),
                        on_choice: move |v: String| {
                            save.edit(|cr| {
                                cr.site.risk_category = RiskCategory::from_id(&v);
                                sync_snow_is(cr);
                            });
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Site class",
                        choice: Some(c.site.site_class.id().to_string()),
                        choices: site_class_choices(),
                        summary: "The soil profile in the top 100 ft. It sets the seismic design values the USGS lookup returns.",
                        refs: vec![Citation::new("ASCE 7", "20.3", "Site class definitions")],
                        uses: save.uses_choice("/site/site_class", &site_class_choices()),
                        on_choice: move |v: String| {
                            save.edit(|cr| cr.site.site_class = SiteClass::from_id(&v));
                            bump_generation(generation);
                        },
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
                        uses: save.uses("/snow/ground_snow_psf"),
                        summary: if uses_w2 { "Risk-targeted: read it for this Risk Category from the ASCE Hazard Tool.".to_string() } else { String::new() },
                        on_value: num(|cr, v| cr.snow.ground_snow_psf = v) }
                    if uses_w2 {
                        EngineerInput { label: "Winter wind parameter W2", value: c.snow.winter_wind_w2, optional: true,
                            uses: save.uses("/snow/winter_wind_w2"),
                            summary: "From the ASCE Hazard Tool; drift heights use it.",
                            on_value: opt(|cr, v| cr.snow.winter_wind_w2 = v) }
                    }
                }
            }
            Pod { collapsible: true, stack: true, title: "Wind",
                Inputs {
                    EngineerInput { label: "Basic wind speed V", unit: "mph", value: Some(c.wind_site.wind_speed_mph),
                        uses: save.uses("/wind_site/wind_speed_mph"),
                        on_value: num(|cr, v| cr.wind_site.wind_speed_mph = v) }
                    EngineerInput {
                        label: "Exposure category",
                        choice: Some(c.wind_site.wind_exposure.id().to_string()),
                        choices: exposure_choices(),
                        summary: "The ground roughness upwind of the site, in each wind direction; use the one that gives the highest wind loads.",
                        refs: vec![Citation::new("ASCE 7", "26.7", "Exposure")],
                        uses: save.uses_choice("/wind_site/wind_exposure", &exposure_choices()),
                        on_choice: move |v: String| {
                            save.edit(|cr| cr.wind_site.wind_exposure = WindExposure::from_id(&v));
                            bump_generation(generation);
                        },
                    }
                    EngineerInput { label: "Topographic factor Kzt", value: Some(c.wind_site.kzt),
                        uses: save.uses("/wind_site/kzt"),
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
                    EngineerInput {
                        label: "Values from",
                        choice: Some(c.soil.source.id().to_string()),
                        choices: vec![
                            Choice::new("presumptive", "IBC presumptive values")
                                .about("Bearing, lateral bearing and friction come from IBC Table 1806.2 for the material class below. No report needed, values are conservative."),
                            Choice::new("geotech", "Geotechnical report")
                                .about("Every soil value is typed from the report; name the report so the sheet cites it."),
                        ],
                        uses: save.uses_choice("/soil/source", &[Choice::plain("presumptive"), Choice::plain("geotech")]),
                        on_choice: move |v: String| {
                            save.edit(|cr| {
                                cr.soil.source = SoilSource::from_id(&v);
                                let f = cr.frame();
                                apply_presumptive_soil(cr, &f);
                            });
                            bump_generation(generation);
                        },
                    }
                    if c.soil.source == SoilSource::Presumptive {
                        EngineerInput {
                            label: "Material class",
                            choice: Some(c.soil.presumptive_class.clone()),
                            choices: soil_choices.clone(),
                            summary: "The soil (or rock) under the footings. Its row of IBC Table 1806.2 gives the presumptive values.",
                            refs: vec![Citation::new("IBC", "Table 1806.2", "Presumptive load-bearing values")],
                            uses: save.uses_choice("/soil/presumptive_class", &soil_choices),
                            on_choice: move |v: String| {
                                save.edit(|cr| {
                                    cr.soil.presumptive_class = v;
                                    let f = cr.frame();
                                    apply_presumptive_soil(cr, &f);
                                });
                                bump_generation(generation);
                            },
                        }
                    } else {
                        EngineerInput {
                            label: "Report",
                            text: c.soil.report.clone(),
                            placeholder: "Firm, report number, date",
                            on_text: move |v: String| {
                                save.edit(|cr| cr.soil.report = v);
                                bump_generation(generation);
                            },
                        }
                    }
                }
                Inputs {
                    EngineerInput { label: "Allowable bearing", uses: save.uses("/materials/soil_bearing_psf"), unit: "psf", value: Some(c.materials.soil_bearing_psf),
                        on_value: num(|cr, v| cr.materials.soil_bearing_psf = v) }
                    EngineerInput { label: "Lateral bearing", uses: save.uses("/soil/lateral_bearing_pcf"), unit: "pcf", value: c.soil.lateral_bearing_pcf, optional: true,
                        placeholder: "table value", on_value: opt(|cr, v| cr.soil.lateral_bearing_pcf = v) }
                    EngineerInput { label: "Friction coefficient", uses: save.uses("/soil/friction"), value: c.soil.friction, optional: true,
                        placeholder: "table value", on_value: opt(|cr, v| cr.soil.friction = v) }
                    EngineerInput { label: "Active EFP", uses: save.uses("/soil/active_efp_pcf"), unit: "pcf", value: c.soil.active_efp_pcf, optional: true,
                        on_value: opt(|cr, v| cr.soil.active_efp_pcf = v) }
                    EngineerInput { label: "At-rest EFP", uses: save.uses("/soil/at_rest_efp_pcf"), unit: "pcf", value: c.soil.at_rest_efp_pcf, optional: true,
                        on_value: opt(|cr, v| cr.soil.at_rest_efp_pcf = v) }
                    EngineerInput { label: "Passive EFP", uses: save.uses("/soil/passive_efp_pcf"), unit: "pcf", value: c.soil.passive_efp_pcf, optional: true,
                        on_value: opt(|cr, v| cr.soil.passive_efp_pcf = v) }
                    EngineerInput { label: "Soil unit weight", uses: save.uses("/soil/unit_weight_pcf"), unit: "pcf", value: c.soil.unit_weight_pcf, optional: true,
                        on_value: opt(|cr, v| cr.soil.unit_weight_pcf = v) }
                    EngineerInput { label: "Frost depth", uses: save.uses("/soil/frost_depth_in"), unit: "in", value: c.soil.frost_depth_in, optional: true,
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
                    EngineerInput { label: "Rainfall intensity (15 min)", uses: save.uses("/rain_ice/rain_intensity_in_hr"), unit: "in/h", value: c.rain_ice.rain_intensity_in_hr, optional: true,
                        on_value: opt(|cr, v| cr.rain_ice.rain_intensity_in_hr = v) }
                    EngineerInput { label: "Ice thickness", uses: save.uses("/rain_ice/ice_thickness_in"), unit: "in", value: c.rain_ice.ice_thickness_in, optional: true,
                        on_value: opt(|cr, v| cr.rain_ice.ice_thickness_in = v) }
                    EngineerInput { label: "Wind with ice", uses: save.uses("/rain_ice/ice_wind_mph"), unit: "mph", value: c.rain_ice.ice_wind_mph, optional: true,
                        on_value: opt(|cr, v| cr.rain_ice.ice_wind_mph = v) }
                }
            }
            Pod { collapsible: true, stack: true, title: "Materials (shared with every calculator)",
                Inputs {
                    EngineerInput { label: "Concrete f′c", uses: save.uses("/materials/concrete_fc_psi"), unit: "psi", value: Some(c.materials.concrete_fc_psi),
                        summary: "Office default 2500 psi for everything unless the project calls for more.",
                        on_value: num(|cr, v| cr.materials.concrete_fc_psi = v) }
                    EngineerInput { label: "Reinforcement fy", uses: save.uses("/materials/rebar_fy_psi"), unit: "psi", value: Some(c.materials.rebar_fy_psi),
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
                        label: "Exposure factor Ce", value: Some(c.snow.snow_ce), uses: save.uses("/snow/snow_ce"),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            save.edit(|cr| cr.snow.snow_ce = v);
                            bump_generation(generation);
                        },
                    }
                    EngineerInput {
                        label: "Thermal factor Ct", value: Some(c.snow.snow_ct), uses: save.uses("/snow/snow_ct"),
                        on_value: move |v: Option<f64>| if let Some(v) = v {
                            save.edit(|cr| cr.snow.snow_ct = v);
                            bump_generation(generation);
                        },
                    }
                    if uses_is {
                        EngineerInput {
                            label: "Importance factor Is", value: Some(c.snow.snow_is), uses: save.uses("/snow/snow_is"),
                            on_value: move |v: Option<f64>| if let Some(v) = v {
                                save.edit(|cr| cr.snow.snow_is = v);
                                bump_generation(generation);
                            },
                        }
                    }
                    EngineerInput {
                        label: "Flat roof snow (override)", unit: "psf", value: c.snow.flat_roof_snow_psf, optional: true, uses: save.uses("/snow/flat_roof_snow_psf"),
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
                        EngineerInput {
                            label: "Name",
                            text: s.name.clone(),
                            on_text: move |v: String| {
                                save.edit(|cr| {
                                    if let Some(surf) = cr.surfaces.get_mut(i) {
                                        surf.name = v;
                                    }
                                });
                                bump_generation(generation);
                            },
                        }
                        EngineerInput {
                            label: "Dead", unit: "psf", value: Some(s.dead_psf), uses: save.uses(&format!("/surfaces/{i}/dead_psf")),
                            on_value: move |v: Option<f64>| if let Some(v) = v {
                                save.edit(|cr| {
                                    if let Some(surf) = cr.surfaces.get_mut(i) {
                                        surf.dead_psf = v;
                                    }
                                });
                                bump_generation(generation);
                            },
                        }
                        EngineerInput {
                            label: "Live load",
                            choice: Some(s.occupancy.id().to_string()),
                            choices: occupancy_choices(),
                            summary: "The use of the surface; its row of Table 4.3-1 gives the uniform live load Lo, unless one is typed.",
                            refs: vec![Citation::new("ASCE 7", "Table 4.3-1", "Minimum uniformly distributed live loads")],
                            uses: save.uses_choice(&format!("/surfaces/{i}/occupancy"), &occupancy_serde_choices()),
                            on_choice: move |v: String| {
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
                        }
                        EngineerInput {
                            label: "Kind",
                            choice: Some(s.kind.id().to_string()),
                            choices: SurfaceKind::ALL.iter().map(|k| Choice::new(k.id(), k.label())).collect::<Vec<_>>(),
                            summary: "What the surface is. A roof carries snow and roof live load, a wall carries wind and seismic, a deck takes the live load of the area it serves.",
                            on_choice: move |v: String| {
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
