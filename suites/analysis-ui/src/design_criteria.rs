//! Design-criteria screens: one Site criteria sheet (pods for location,
//! snow, wind, seismic, soil, rain and ice) and the building
//! sheets (roof snow, wind, building loads).
//! All share one project criteria store via [`super::criteria_save`].

use dioxus::prelude::*;
use serde::Deserialize;
use ses_calc::sketch::View;
use ses_calc_ui::SketchView;
use ses_criteria::seismic_input_views::paths as gp;
use ses_criteria::{
    Adoption, BuildingSurface, SeismicSnapshot, DesignCriteria, LiveLoadOccupancy, LoadType, RiskCategory, SheetPod,
    SiteClass, SoilSource, SurfaceKind, SurfaceLoad, apply_presumptive_soil,
    evaluate_building_loads, evaluate_site_sheet, evaluate_snow, soil_class_label,
};
use ses_criteria::seismic_motion::TypedMotion;
use ses_criteria::snow_input_views::{factors as snow_factors, paths as p, snow_pictures};
use ses_ports::NodeRef;
use ses_ui::{
    Banner, Button, Choice, Citation, Commands, ConfirmButton, EmptyState, EngineerInput, Inputs, Page, Pod, ProjectSelect, Stat, Stats, Tone,
    Wide, bump_generation, use_action, use_api, use_get_when, use_page_generation,
    use_project_scope, use_sheet,
};
use suite_analysis::client;
use suite_analysis::dto::*;

use super::criteria_save::{ProjectCriteriaSave, use_project_criteria};
use super::history::HistoryRestore;
use super::pictured::{At, Figures, Lit, Pictured};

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
pub(crate) fn adoption_choices() -> Vec<Choice> {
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
/// One typed ground motion value: where it is kept, its label, unit, what
/// it is, its provision, and its path on the pictures.
type MotionField = (fn(&mut TypedMotion) -> &mut Option<f64>, &'static str, &'static str, &'static str, &'static str, &'static str);

const MOTION_FIELDS: [MotionField; 7] = [
    (|t| &mut t.ss, "Mapped SS", "g", "Short-period acceleration from the map. In ASCE 7-16 it gives SDS with Fa; in 7-22 it is for reference.", "11.4.2", gp::SS),
    (|t| &mut t.s1, "Mapped S1", "g", "1-second acceleration from the map. At 0.75 g the design category is E; at 0.6 g Cs has a higher lower limit.", "11.4.2", gp::S1),
    (|t| &mut t.sms, "SMS", "g", "Short-period acceleration with the soil in it. Blank: worked from SS where the edition has Fa.", "11.4.4", gp::SMS),
    (|t| &mut t.sm1, "SM1", "g", "1-second acceleration with the soil in it. Blank: worked from S1 where the edition has Fv.", "11.4.4", gp::SM1),
    (|t| &mut t.sds, "SDS", "g", "Design short-period acceleration. Typed here, it is used as it is. Blank: 2/3 of SMS.", "11.4.5", gp::SDS),
    (|t| &mut t.sd1, "SD1", "g", "Design 1-second acceleration. Typed here, it is used as it is. Blank: 2/3 of SM1.", "11.4.5", gp::SD1),
    (|t| &mut t.tl, "TL", "s", "Long-period transition period. Blank: 8 s. It never governs a house.", "11.4.6", gp::TL),
];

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
            if save.project_id().is_empty() {
                p { class: "muted", "Choose a project first. What you type below is kept in it, and nothing is worked until then." }
            }
        }
    }
}

/// Work the sheet again when its criteria are swapped as a whole: another
/// project picked on the page, or an old revision restored.
pub(super) fn use_history_restore(save: ProjectCriteriaSave, generation: Signal<u64>) {
    let project = save.project_id();
    // The sheet's memo still holds the last project's document until it runs
    // again, and picking a project is not an edit that would run it.
    use_effect(use_reactive!(|project| {
        if !project.is_empty() {
            bump_generation(generation);
        }
    }));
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
.in-figs { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(250px, 100%), 1fr)); gap: 8px; }
.in-figs figure { margin: 0; min-width: 0; }
.in-figs figcaption { font-size: 11px; line-height: 1.45; color: var(--muted); text-align: center; margin-top: 2px; }
.in-pair { container: pair / inline-size; }
.in-row { display: flex; flex-direction: column; gap: 10px; }
@container pair (min-width: 600px) {
  .in-row { flex-direction: row; align-items: flex-start; }
  .in-row > .pod-wide { flex: 1 1 0; position: sticky; top: 0; }
  .in-row > .pod-inputs { flex: 0 0 21.5rem; margin: 0; }
}
.at { border-radius: 6px; transition: background .12s; }
.at.lit { background: var(--accent-tint, rgba(43,108,176,.10)); }
/* A figure's table has a column for every surface: twelve in load case B. */
.code-table { overflow-x: auto; }
.code-table table { font-size: 11px; }
.code-table table th, .code-table table td { padding: 2px 3px; white-space: nowrap; }
.sheet-pod table { width: 100%; border-collapse: collapse; font-size: 13px; }
.sheet-pod td { padding: 4px 8px; border-bottom: 1px solid var(--line, #ddd); vertical-align: top; }
.sheet-pod td.sym { width: 64px; font-style: italic; }
.sheet-pod td.val { text-align: right; white-space: nowrap; font-variant-numeric: tabular-nums; font-weight: 600; }
.sheet-pod td.val.words { white-space: normal; width: 45%; }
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
                            td { class: if line.value.is_some() { "val" } else { "val words" }, "{line.display()}" }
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

/// The way out of a sheet that has no building to work on: the page where
/// the building's sizes come from the 3D model, or are typed.
#[component]
pub fn TypeBuilding(needs: String, #[props(default)] instead: String) -> Element {
    let scope = use_project_scope();
    let Some(project) = scope.map(|s| s()) else { return rsx! {} };
    rsx! {
        Banner { tone: Tone::Info, message: format!("{needs} Building sizes fills it in from the 3D model, or you can type it there. {instead}") }
        div { style: "margin: 8px 0 12px;",
            Button {
                onclick: move |_| { navigator().push(ses_ui::project_path(&project, &format!("engineering/{}", ses_criteria::GEOMETRY_ID))); },
                "Open Building sizes"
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
    let wind_entry = super::wind_inputs::use_entry(save, generation);
    let wind_pictures = use_sheet(generation, move || ses_criteria::wind_input_views::input_pictures(&save.criteria(), ses_criteria::WIND_BUILDING_ID, ""));
    let seismic_lit: Lit = use_signal(|| None);
    let seismic_pictures = use_sheet(generation, move || ses_criteria::seismic_input_views::ground_pictures(&save.criteria()));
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
                edition: site.asce7_key(),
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

    let doc = super::report::SheetDoc::criteria(ses_criteria::SITE_ID, &save.criteria(), &ses_ui::use_principal().name);

    rsx! {
        style { {SHEET_CSS} }
        Page {
            title: "Site criteria",
            subtitle: Some(site_subtitle),
            status: save.status_bar(),
            commands: rsx! {
                Commands {
                    Button { icon: "import", busy: action.busy(), onclick: do_fill, "Fill from coordinates" }
                    Button { icon: "lateral", busy: action.busy(), onclick: do_lookup, "Look up seismic (USGS)" }
                }
            },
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
                    At { path: gp::SITE_CLASS, lit: seismic_lit, EngineerInput {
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
                    } }
                }
            }
            Pod { collapsible: true, stack: true, title: "From the site coordinates",
                p { class: "muted", "Ground elevation (USGS) and the topographic factor Kzt from the terrain around the site (USGS 3DEP), as proposals to accept. Uses latitude and longitude when entered, otherwise the address. Takes up to half a minute." }
                if let Some(d) = data_sheet.clone() {
                    super::site_data_view::SiteDataPanel { sheet: d, proposals: proposals.clone(), on_accept }
                }
            }
            Pod { collapsible: true, stack: true, title: "Snow",
                Pictured { views: vec![snow_factors(&c)], lit: wind_entry.lit,
                    Inputs {
                        At { path: p::PG, lit: wind_entry.lit,
                            EngineerInput { label: "Ground snow pg", unit: "psf", value: Some(c.snow.ground_snow_psf),
                                uses: save.uses(p::PG),
                                summary: if uses_w2 { "Risk-targeted: read it for this Risk Category from the ASCE Hazard Tool.".to_string() } else { String::new() },
                                on_value: num(|cr, v| cr.snow.ground_snow_psf = v) }
                        }
                        if uses_w2 {
                            At { path: p::W2, lit: wind_entry.lit,
                                EngineerInput { label: "Winter wind parameter W2", value: c.snow.winter_wind_w2, optional: true,
                                    uses: save.uses(p::W2),
                                    summary: "From the ASCE Hazard Tool; drift heights use it.",
                                    on_value: opt(|cr, v| cr.snow.winter_wind_w2 = v) }
                            }
                        }
                    }
                }
            }
            {super::wind_inputs::site_wind_pod(wind_entry, &c, &ses_criteria::wind_inputs::code_values(&c), &wind_pictures(), false)}
            Pod { collapsible: true, stack: true, title: "Seismic",
                p { class: "muted", "Look the values up for the address, Risk Category and site class above in the adopted edition, or type them. A lookup replaces what is typed. ASCE 7-16 works SDS and SD1 from SS and S1; ASCE 7-22 needs SDS and SD1 (or SMS and SM1) from the ASCE Hazard Tool." }
                Pictured { views: seismic_pictures(), lit: seismic_lit,
                    Inputs {
                        for (field, label, unit, summary, loc, path) in MOTION_FIELDS {
                            At { key: "{label}", path, lit: seismic_lit, EngineerInput {
                                label,
                                unit,
                                value: c.seismic.as_ref().and_then(|s| s.typed).and_then(|mut t| *field(&mut t)),
                                optional: true,
                                placeholder: "not typed",
                                summary,
                                refs: vec![Citation::new("ASCE 7", loc, "Seismic ground motion values")],
                                on_value: move |v: Option<f64>| {
                                    save.edit(|cr| {
                                        // A frozen 7-22 lookup is replaced: its values were not typed.
                                        let mut t = cr.seismic.as_ref().and_then(|s| s.typed).unwrap_or_default();
                                        *field(&mut t) = v;
                                        cr.seismic = (!t.is_empty()).then(|| SeismicSnapshot::typed(t));
                                    });
                                    bump_generation(generation);
                                },
                            } }
                        }
                    }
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
        }
        super::result_views::ResultsPage {
            doc,
            sheet: Some(save.project_id()).filter(|p| !p.is_empty()),
            title: "Sheet",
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

/// Roof snow (a building sheet, ADR 0073). Left: the roofs, each typed or
/// following a part on Building sizes, then the factors every roof starts
/// from. Right: ps of every roof first, then how each was found, the
/// unbalanced, drift and sliding cases, and sections.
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
    let subtitle = match sheet.as_ref().filter(|s| !s.roofs.is_empty()) {
        Some(s) => format!(
            "{asce}, pg {} psf · ps {}",
            c.snow.ground_snow_psf,
            s.roofs.iter().map(|r| format!("{} {} psf", r.name, num1(r.ps))).collect::<Vec<_>>().join(" · ")
        ),
        None => format!("{asce} roof snow from the site's pg {} psf", c.snow.ground_snow_psf),
    };
    // Drawn roofs no typed roof follows yet.
    let untyped: Vec<ses_criteria::Block> = c
        .building
        .blocks
        .iter()
        .filter(|b| !c.roofs.iter().any(|r| r.part.as_deref() == Some(b.id.as_str())))
        .cloned()
        .collect();

    let lit: Lit = use_signal(|| None);
    let mut step = use_signal(String::new);
    let pics = use_sheet(generation, move || snow_pictures(&save.criteria(), &step()))();
    let steps: Vec<Choice> = pics.steps.iter().map(|(id, name)| Choice::new(id.clone(), name.clone())).collect();

    let doc = super::report::SheetDoc::criteria(ses_criteria::SNOW_ID, &save.criteria(), &ses_ui::use_principal().name);

    rsx! {
        style { {SHEET_CSS} }
        style { {ROOF_CSS} }
        Page {
            title: "Roof snow",
            subtitle: Some(subtitle),
            status: save.status_bar(),
            commands: rsx! {
                Commands {
                    Button {
                        icon: "plus",
                        onclick: move |_| {
                            save.edit(|cr| {
                                let id = ses_criteria::SnowRoof::next_id(&cr.roofs);
                                let name = format!("Roof {}", cr.roofs.len() + 1);
                                cr.roofs.push(ses_criteria::SnowRoof::new(&id, &name));
                            });
                            bump_generation(generation);
                            save.save_now();
                        },
                        "Add roof"
                    }
                    for b in untyped.iter().cloned() {
                        Button {
                            key: "{b.id}", icon: "copy",
                            onclick: {
                                let b = b.clone();
                                move |_| {
                                let b = b.clone();
                                save.edit(move |cr| {
                                    let mut r = ses_criteria::SnowRoof::following(&b);
                                    r.id = ses_criteria::SnowRoof::next_id(&cr.roofs);
                                    cr.roofs.push(r);
                                });
                                bump_generation(generation);
                                save.save_now();
                            }},
                            "Type factors for {b.name}"
                        }
                    }
                }
            },
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            if c.building.blocks.is_empty() {
                TypeBuilding { needs: "No building yet. Drift, sliding snow and the roof steps come from it." }
            }
            Pod { collapsible: true, stack: true, title: "Roofs",
                p { class: "muted",
                    "Type each roof. A roof that follows a part on Building sizes reads every number you leave blank from it. "
                    "Drawn roofs nobody typed are loaded with the factors below. Ground snow pg and Risk Category are on Site criteria."
                }
                for (i, roof) in c.roofs.iter().cloned().enumerate() {
                    {roof_card(save, generation, i, roof, c.clone(), pics.roofs.get(i).cloned().unwrap_or_default(), lit)}
                }
            }
            if !pics.steps.is_empty() {
                Pod { collapsible: true, stack: true, title: "Drift and sliding snow where a roof steps down",
                    if let Some(m) = pics.missing.clone() {
                        Banner { tone: Tone::Warn, message: m }
                    }
                    if steps.len() > 1 {
                        Inputs {
                            EngineerInput { label: "Step shown", choice: Some(pics.shown.clone()), choices: steps,
                                summary: "Which roof step the drawing is of. It changes nothing in the calculation.",
                                on_choice: move |v: String| step.set(v) }
                        }
                    }
                    Figures { views: pics.step.clone(), lit }
                }
            }
            Pod { collapsible: true, stack: true, title: "Factors for every roof",
                p { class: "muted", "A roof uses these unless it names its own thermal condition, exposure or typed Ce and Ct." }
                Pictured { views: pics.factors.clone(), lit,
                    Inputs {
                        At { path: p::CE, lit,
                            EngineerInput {
                                label: "Exposure factor Ce", value: Some(c.snow.snow_ce), uses: save.uses("/snow/snow_ce"),
                                summary: "Table 7.3-1: wind scours exposed roofs (smaller Ce) and leaves sheltered ones loaded (larger Ce). 1.0 is a partially exposed roof in exposure B or C.",
                                refs: vec![Citation::new("ASCE 7", "Table 7.3-1", "Exposure factor Ce")],
                                on_value: move |v: Option<f64>| if let Some(v) = v {
                                    save.edit(|cr| cr.snow.snow_ce = v);
                                    bump_generation(generation);
                                },
                            }
                        }
                        At { path: p::CT, lit,
                            EngineerInput {
                                label: "Thermal factor Ct", value: Some(c.snow.snow_ct), uses: save.uses("/snow/snow_ct"),
                                summary: "Table 7.3-2: warm roofs melt snow (Ct 1.0), cold and unheated ones keep it (1.1 to 1.3). Under ASCE 7-22 a heated roof's Ct comes from its R-value: give the roof a thermal condition to use that.",
                                refs: vec![Citation::new("ASCE 7", "Table 7.3-2", "Thermal factor Ct")],
                                on_value: move |v: Option<f64>| if let Some(v) = v {
                                    save.edit(|cr| cr.snow.snow_ct = v);
                                    bump_generation(generation);
                                },
                            }
                        }
                        if uses_is {
                            At { path: p::IS, lit,
                                EngineerInput {
                                    label: "Importance factor Is", value: Some(c.snow.snow_is), uses: save.uses("/snow/snow_is"),
                                    summary: "ASCE 7-16 only (Table 1.5-2, by Risk Category). ASCE 7-22 maps pg by Risk Category instead.",
                                    on_value: move |v: Option<f64>| if let Some(v) = v {
                                        save.edit(|cr| cr.snow.snow_is = v);
                                        bump_generation(generation);
                                    },
                                }
                            }
                        }
                        At { path: p::PF, lit,
                            EngineerInput {
                                label: "Flat roof snow (override)", unit: "psf", value: c.snow.flat_roof_snow_psf, optional: true, uses: save.uses("/snow/flat_roof_snow_psf"),
                                placeholder: "computed",
                                summary: "Typed, it is pf for every roof (their own Ce and Ct are then not used). Leave blank to compute pf per roof.",
                                on_value: move |v: Option<f64>| {
                                    save.edit(|cr| cr.snow.flat_roof_snow_psf = v);
                                    bump_generation(generation);
                                },
                            }
                        }
                    }
                }
            }
        }
        super::result_views::ResultsPage {
            doc,
            sheet: Some(save.project_id()).filter(|p| !p.is_empty()),
            title: "Sheet",
            notices: rsx! {
                if let Some(e) = err.clone() {
                    Banner { tone: Tone::Bad, message: e }
                }
            },
            match sheet {
                None => rsx! { EmptyState { message: "Enter snow values to see the sheet." } },
                Some(s) => rsx! {
                    Pod { stack: true, title: "Sloped roof snow ps",
                        if s.roofs.is_empty() {
                            EmptyState { message: "Add a roof (or type the building on Building sizes) to get ps." }
                        } else {
                            Stats {
                                for r in s.roofs.iter() {
                                    Stat { key: "{r.id}", label: format!("{}: ps", r.name), value: format!("{} psf", num1(r.ps)) }
                                }
                            }
                            Wide {
                            div { class: "sheet-pod roof-ps",
                                table {
                                    thead {
                                        tr {
                                            th { "Roof" } th { "Slope" } th { "Ce" } th { "Ct" } th { "Surface" }
                                            th { "Cs" } th { "pf" } th { "ps" } th { "pm" } th { "Uniform" }
                                        }
                                    }
                                    tbody {
                                        for r in s.roofs.iter() {
                                            tr { key: "{r.id}",
                                                td { strong { "{r.name}" } div { class: "muted", "{r.from}" } }
                                                td { class: "val", "{slope_text(r)}" }
                                                td { class: "val", "{num2(r.ce)}" }
                                                td { class: "val", "{num2(r.ct)}" }
                                                td { if r.slippery { "slippery" } else { "not slippery" } }
                                                td { class: "val", "{num2(r.cs)}" }
                                                td { class: "val", "{num1(r.pf)}" }
                                                td { class: "val ps", "{num1(r.ps)}" }
                                                td { class: "val", {r.pm.map(num1).unwrap_or_else(|| "—".into())} }
                                                td { class: "val", "{num1(r.uniform)} psf" }
                                            }
                                        }
                                    }
                                }
                                p { class: "muted",
                                    "ps = Cs pf, each roof with its own Ce and Ct. Under 15° the minimum pm is a separate uniform case (Uniform shows the larger); drifts, sliding and unbalanced snow add to ps, never to pm."
                                }
                            }
                            }
                        }
                    }
                    for pod in s.pods.iter().filter(|p| p.id.starts_with("roof-")) {
                        Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod: pod.clone() }
                        }
                    }
                    if !s.views.is_empty() {
                        Pod { collapsible: true, stack: true, title: "Snow on the building",
                            Wide {
                            div { class: "snow-views",
                                for v in s.views.iter() {
                                    figure { key: "{v.id}",
                                        figcaption { "{v.title}" }
                                        SketchView { sketch: v.sketch.clone() }
                                    }
                                }
                            }
                            }
                        }
                    }
                    for pod in s.pods.iter().filter(|p| !p.id.starts_with("roof-")) {
                        Pod { collapsible: true, stack: true, key: "{pod.id}", title: pod.title.clone(),
                            SheetPodView { pod: pod.clone() }
                        }
                    }
                    Pod { collapsible: true, stack: true, title: "Flat roof snow (sheet factors)",
                        SheetPodView { pod: SheetPod { id: "roof_snow".into(), title: "Roof snow".into(), lines: s.lines.clone(), notes: vec![] } }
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

const ROOF_CSS: &str = r#"
.roof-card { border: 1px solid var(--line, #ddd); border-radius: 6px; padding: 8px; margin-bottom: 8px; }
.roof-card .roof-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; margin-bottom: 4px; }
.roof-ps th { text-align: left; font-size: 12px; font-weight: 600; padding: 4px 8px; border-bottom: 1px solid var(--line, #ddd); }
.roof-ps td.ps { font-size: 15px; }
"#;

fn num1(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

fn num2(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn slope_text(r: &ses_criteria::RoofPs) -> String {
    if r.shape == ses_criteria::RoofForm::Flat {
        "flat".into()
    } else {
        format!("{} on 12 ({}°)", num2(r.pitch), num1(r.slope_deg))
    }
}

fn shape_choices(drawn: bool) -> Vec<Choice> {
    use ses_criteria::RoofForm;
    let mut out = Vec::new();
    if drawn {
        out.push(Choice::new("drawing", "As drawn").about("Read the roof shape from the part on Building sizes."));
    }
    for (f, label, about) in [
        (RoofForm::Gable, "Gable", "Two slopes meeting at a ridge, gable ends. Unbalanced snow applies from 1/2 on 12 to 7 on 12 (7.6.1)."),
        (RoofForm::Hip, "Hip", "Slopes on every side. Unbalanced snow as for a gable (7.6.1)."),
        (RoofForm::Mono, "Mono-slope", "One slope (shed or porch roof). No unbalanced case; it can slide snow onto a lower roof at its low eave."),
        (RoofForm::Flat, "Flat", "No slope: Cs = 1 and the low-slope minimum pm applies."),
    ] {
        out.push(Choice::new(shape_id(f), label).about(about));
    }
    out
}

fn shape_id(f: ses_criteria::RoofForm) -> &'static str {
    use ses_criteria::RoofForm;
    match f {
        RoofForm::Flat => "flat",
        RoofForm::Gable => "gable",
        RoofForm::Hip => "hip",
        RoofForm::Mono => "mono",
    }
}

fn shape_from(id: &str) -> Option<ses_criteria::RoofForm> {
    use ses_criteria::RoofForm;
    RoofForm::ALL.into_iter().find(|f| shape_id(*f) == id)
}

fn thermal_choices() -> Vec<Choice> {
    ses_criteria::Thermal::ALL.into_iter().map(|t| Choice::new(t.id(), t.label()).about(t.about())).collect()
}

fn roof_exposure_choices() -> Vec<Choice> {
    ses_criteria::RoofExposure::ALL.into_iter().map(|t| Choice::new(t.id(), t.label()).about(t.about())).collect()
}

fn surface_choices() -> Vec<Choice> {
    ses_criteria::RoofSurface::ALL.into_iter().map(|t| Choice::new(t.id(), t.label()).about(t.about())).collect()
}

fn members_choices() -> Vec<Choice> {
    ses_criteria::RoofMembers::ALL.into_iter().map(|t| Choice::new(t.id(), t.label()).about(t.about())).collect()
}

fn yes_no_choices() -> Vec<Choice> {
    vec![
        Choice::new("no", "Not ventilated").about("Insulation tight to the roof deck (cathedral ceiling, SIP, spray foam under the deck)."),
        Choice::new("yes", "Ventilated").about("An air space vented to outside between the insulation and the roof deck (vented attic). Under ASCE 7-16 it lowers the R needed for the slippery line and for no ice dam load (20 instead of 30)."),
    ]
}

/// One typed roof: what it follows, its geometry (blank: from the
/// drawing), and what only the roof knows.
fn roof_card(save: ProjectCriteriaSave, generation: Signal<u64>, i: usize, roof: ses_criteria::SnowRoof, c: DesignCriteria, views: Vec<View>, lit: Lit) -> Element {
    let change = move |f: Box<dyn FnOnce(&mut ses_criteria::SnowRoof)>| {
        save.edit(|cr| {
            if let Some(r) = cr.roofs.get_mut(i) {
                f(r);
            }
        });
        bump_generation(generation);
    };
    let at = |field: &str| format!("/roofs/{i}/{field}");
    let drawn = roof.part.as_deref().and_then(|p| c.building.blocks.iter().find(|b| b.id == p)).cloned();
    let mut parts = vec![Choice::new("none", "Nothing drawn yet").about("Every number of this roof is typed here.")];
    parts.extend(c.building.blocks.iter().map(|b| {
        Choice::new(b.id.clone(), b.name.clone()).about(format!(
            "From Building sizes: {} on 12, {} ft eave to ridge. Blank numbers here are read from it, so they follow it as it changes.",
            num2(b.pitch),
            num1(b.run_ft())
        ))
    }));
    let from = |v: Option<String>, fallback: &str| v.map(|s| format!("{s} drawn")).unwrap_or_else(|| fallback.to_string());
    let shape = match (roof.shape, &drawn) {
        (Some(f), _) => shape_id(f).to_string(),
        (None, Some(_)) => "drawing".into(),
        (None, None) => "gable".into(),
    };
    let r_needed = matches!(roof.thermal, ses_criteria::Thermal::Heated | ses_criteria::Thermal::Building);
    rsx! {
        div { class: "roof-card", key: "{roof.id}",
            div { class: "roof-head",
                strong { "{roof.name}" }
                Button {
                    onclick: move |_| {
                        save.edit(|cr| {
                            if i < cr.roofs.len() {
                                cr.roofs.remove(i);
                            }
                        });
                        bump_generation(generation);
                        save.save_now();
                    },
                    "Remove"
                }
            }
            Pictured { views, lit,
                Inputs {
                    EngineerInput {
                        label: "Name",
                        text: roof.name.clone(),
                        on_text: move |v: String| change(Box::new(move |r| r.name = v)),
                    }
                    EngineerInput {
                        label: "Follows drawn part",
                        choice: Some(roof.part.clone().unwrap_or_else(|| "none".into())),
                        choices: parts.clone(),
                        summary: "Link this roof to a roof on Building sizes. What you leave blank below (slope, shape, eave to ridge, overhang) is then read from it.",
                        on_choice: move |v: String| {
                            save.edit(|cr| {
                                let blocks = &cr.building.blocks;
                                let Some(r) = cr.roofs.get_mut(i) else { return };
                                let was = r.part.as_deref().and_then(|p| blocks.iter().find(|b| b.id == p));
                                r.follow(blocks.iter().find(|b| b.id == v), was);
                            });
                            bump_generation(generation);
                        },
                    }
                    At { path: at("shape"), lit,
                        EngineerInput {
                            label: "Roof shape",
                            choice: Some(shape),
                            choices: shape_choices(drawn.is_some()),
                            summary: "The shape decides the unbalanced case (gable and hip) and where snow slides off.",
                            refs: vec![Citation::new("ASCE 7", "7.6.1", "Unbalanced snow on hip and gable roofs")],
                            uses: save.uses_choice(&at("shape"), &shape_choices(false)),
                            on_choice: move |v: String| change(Box::new(move |r| r.shape = shape_from(&v))),
                        }
                    }
                    At { path: at("pitch"), lit,
                        EngineerInput {
                            label: "Slope (rise in 12)", unit: "in/12", value: roof.pitch, optional: true,
                            placeholder: from(drawn.as_ref().map(|b| num2(b.pitch)), "6"),
                            summary: "Rise in 12 of run. The slope angle θ sets Cs: snow slides off steeper roofs.",
                            refs: vec![Citation::new("ASCE 7", "Fig. 7.4-1", "Roof slope factor Cs")],
                            uses: save.uses(&at("pitch")),
                            on_value: move |v: Option<f64>| change(Box::new(move |r| r.pitch = v)),
                        }
                    }
                    At { path: at("eave_to_ridge_ft"), lit,
                        EngineerInput {
                            label: "Eave to ridge, horizontal", unit: "ft", value: roof.eave_to_ridge_ft, optional: true,
                            placeholder: from(drawn.as_ref().map(|b| num1(b.run_ft())), "15"),
                            summary: "W in 7.6.1: 20 ft or less is a narrow roof (uniform leeward load); wider roofs get a drift-shaped surcharge at the ridge. For a mono-slope, the full width.",
                            refs: vec![Citation::new("ASCE 7", "7.6.1", "Unbalanced snow on hip and gable roofs")],
                            uses: save.uses(&at("eave_to_ridge_ft")),
                            on_value: move |v: Option<f64>| change(Box::new(move |r| r.eave_to_ridge_ft = v)),
                        }
                    }
                    At { path: at("overhang_ft"), lit,
                        EngineerInput {
                            label: "Eave overhang", unit: "ft", value: roof.overhang_ft, optional: true,
                            placeholder: from(drawn.as_ref().map(|b| num1(b.eave_overhang())), "none"),
                            summary: "Horizontal overhang past the wall at the eaves. Warm roofs carry an ice dam load of 2 pf on it.",
                            refs: vec![Citation::new("ASCE 7", "7.4.5", "Ice dams and icicles along eaves")],
                            uses: save.uses(&at("overhang_ft")),
                            on_value: move |v: Option<f64>| change(Box::new(move |r| r.overhang_ft = v)),
                        }
                    }
                    At { path: at("thermal"), lit,
                        EngineerInput {
                            label: "Thermal condition",
                            choice: Some(roof.thermal.id().to_string()),
                            choices: thermal_choices(),
                            summary: "Sets Ct (Table 7.3-2). Cold roofs keep more snow and get a steeper Cs curve.",
                            refs: vec![Citation::new("ASCE 7", "Table 7.3-2", "Thermal factor Ct")],
                            uses: save.uses_choice(&at("thermal"), &thermal_choices()),
                            on_choice: move |v: String| change(Box::new(move |r| r.thermal = ses_criteria::Thermal::from_id(&v))),
                        }
                    }
                    At { path: at("r_value"), lit,
                        EngineerInput {
                            label: "Roof R-value", value: roof.r_value, optional: true,
                            placeholder: if r_needed { "enter".to_string() } else { "not needed".to_string() },
                            summary: "Thermal resistance of the roof (insulation and assembly), ft² h °F/Btu. ASCE 7-22 heated roofs: sets Ct (Table 7.3-3; more insulation, colder roof, more snow). ASCE 7-16 warm roofs: R of 30 or more (20 if ventilated) allows the slippery line and removes the ice dam load. Blank counts as poorly insulated for ice dams and as the most insulated row for 7-22 Ct, the safe side of each.",
                            refs: vec![Citation::new("ASCE 7", "7.4.1", "Warm roof slope factor")],
                            uses: save.uses(&at("r_value")),
                            on_value: move |v: Option<f64>| change(Box::new(move |r| r.r_value = v)),
                        }
                    }
                    EngineerInput {
                        label: "Ventilation",
                        choice: Some(if roof.ventilated { "yes" } else { "no" }.to_string()),
                        choices: yes_no_choices(),
                        uses: save.uses(&at("ventilated")),
                        on_choice: move |v: String| change(Box::new(move |r| r.ventilated = v == "yes")),
                    }
                    At { path: at("exposure"), lit,
                        EngineerInput {
                            label: "Exposure",
                            choice: Some(roof.exposure.id().to_string()),
                            choices: roof_exposure_choices(),
                            summary: format!("Sets Ce from Table 7.3-1 for the site's terrain (wind exposure {}).", c.wind_site.wind_exposure.id()),
                            refs: vec![Citation::new("ASCE 7", "Table 7.3-1", "Exposure factor Ce")],
                            uses: save.uses_choice(&at("exposure"), &roof_exposure_choices()),
                            on_choice: move |v: String| change(Box::new(move |r| r.exposure = ses_criteria::RoofExposure::from_id(&v))),
                        }
                    }
                    At { path: at("surface"), lit,
                        EngineerInput {
                            label: "Surface",
                            choice: Some(roof.surface.id().to_string()),
                            choices: surface_choices(),
                            summary: "Slippery and unobstructed roofs shed snow at lower slopes (dashed lines of Fig. 7.4-1), and slide snow onto a lower roof from 1/4 on 12.",
                            refs: vec![Citation::new("ASCE 7", "Fig. 7.4-1", "Roof slope factor Cs")],
                            uses: save.uses_choice(&at("surface"), &surface_choices()),
                            on_choice: move |v: String| change(Box::new(move |r| r.surface = ses_criteria::RoofSurface::from_id(&v))),
                        }
                    }
                    At { path: at("members"), lit,
                        EngineerInput {
                            label: "Framed with",
                            choice: Some(roof.members.id().to_string()),
                            choices: members_choices(),
                            summary: "Decides the unbalanced snow of a roof with 20 ft or less from eave to ridge: one uniform leeward load for simple rafters, a surcharge beside the ridge for trusses.",
                            refs: vec![Citation::new("ASCE 7", "7.6.1", "Unbalanced snow on hip and gable roofs")],
                            uses: save.uses_choice(&at("members"), &members_choices()),
                            on_choice: move |v: String| change(Box::new(move |r| r.members = ses_criteria::RoofMembers::from_id(&v))),
                        }
                    }
                    At { path: at("ct"), lit,
                        EngineerInput {
                            label: "Ct (typed)", value: roof.ct, optional: true,
                            placeholder: "from above",
                            summary: "Typed, it wins over the thermal condition.",
                            uses: save.uses(&at("ct")),
                            on_value: move |v: Option<f64>| change(Box::new(move |r| r.ct = v)),
                        }
                    }
                    At { path: at("ce"), lit,
                        EngineerInput {
                            label: "Ce (typed)", value: roof.ce, optional: true,
                            placeholder: "from above",
                            summary: "Typed, it wins over the exposure.",
                            uses: save.uses(&at("ce")),
                            on_value: move |v: Option<f64>| change(Box::new(move |r| r.ce = v)),
                        }
                    }
                }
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

    let no_dead = c.surfaces.iter().filter(|s| s.dead_psf == 0.0).map(|s| s.name.clone()).collect::<Vec<_>>().join(", ");

    let doc = super::report::SheetDoc::criteria(ses_criteria::BUILDING_LOADS_ID, &save.criteria(), &ses_ui::use_principal().name);

    rsx! {
        Page {
            title: "Building loads",
            subtitle: Some("Surfaces and Table 4.3-1 live loads".into()),
            status: save.status_bar(),
            commands: rsx! {
                Commands {
                    // Replaces the surfaces only. It used to replace the whole
                    // criteria, which wiped site, seismic and snow.
                    ConfirmButton {
                        label: "Residential surfaces",
                        confirm_label: "Replace them",
                        prompt: Some("Replace every surface on this sheet with the residential set?".to_string()),
                        icon: "home",
                        on_confirm: move |_| {
                            save.edit(|cr| cr.use_residential_surfaces());
                            bump_generation(generation);
                            save.save_now();
                        },
                    }
                    Button {
                        icon: "plus",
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
            },
            notices: rsx! {
                Banner { tone: Tone::Warn, message: REVIEW_NOTICE.to_string() }
                {action.error()}
            },
            on_commit,
            generation,
            {project_picker(save, scope)}
            if !no_dead.is_empty() {
                Banner { tone: Tone::Warn, message: format!("Dead load is 0 psf on {no_dead}. The totals leave it out until you type it.") }
            }
            Pod { collapsible: true, stack: true, title: "Building surfaces",
                if c.surfaces.is_empty() {
                    EmptyState { message: "No surfaces yet. Add one, or start from the residential set, with the buttons below." }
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
        super::result_views::ResultsPage {
            doc,
            sheet: Some(save.project_id()).filter(|p| !p.is_empty()),
            title: "Sheet",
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
                                }
                                if let (Some(a), Some(u)) = (&line.asd, &line.strength) {
                                    div {
                                        "{a.name} = {a.psf:.1} psf (allowable stress) · {u.name} = {u.psf:.1} psf (strength)"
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
