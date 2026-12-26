//! `/analysis/office`: what the office starts every new project with
//! (ADR 0218), and the wood boxes it shares with Building criteria.

use dioxus::prelude::*;
use ses_criteria::{Adoption, OfficeDefaults};
use ses_ui::{
    Banner, Button, Choice, Citation, Commands, Doc, DocSpec, EngineerInput, Inputs, Page, Pod, Ribbon, RibbonGroup, RibbonLink, Stage, Stored,
    Suite, Tone, bump_generation, use_doc, use_doc_form, use_page_generation, use_principal,
};
use ses_wood::starts::SPACINGS;
use ses_wood::{SheetStarts, WoodStock};
use ses_wood::beam::products;
use ses_wood::lumber::Species;
use suite_analysis::client;
use suite_analysis::dto::OfficeDefaultsDto;

pub const PATH: &str = "/analysis/office";

fn spec() -> DocSpec<OfficeDefaultsDto> {
    // The bookkeeping stays out of the draft, so it never looks like an edit.
    fn stored(mut dto: OfficeDefaultsDto) -> Stored<OfficeDefaultsDto> {
        let revision = std::mem::take(&mut dto.version);
        dto.updated_at = 0;
        Stored { doc: dto, revision }
    }
    DocSpec::new(
        |api| async move { Ok(stored(api.get(&client::office_defaults()).await?)) },
        |api, d: OfficeDefaultsDto, version| async move { Ok(stored(client::save_office_defaults(&api, &d.defaults, version).await?)) },
    )
}

/// The office's defaults, shared by everyone signed in to the office.
pub fn use_office_defaults() -> Option<Doc<OfficeDefaultsDto>> {
    use_doc(Some(suite_analysis::keys::office_defaults()), spec)
}

fn choices(list: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>) -> Vec<Choice> {
    list.into_iter().map(|(id, label)| Choice::new(id, label)).collect()
}

/// One box of a [`WoodStock`]: its field, what it is called, its options,
/// and how a pick is written.
pub struct WoodBox {
    pub field: &'static str,
    pub label: &'static str,
    pub summary: &'static str,
    pub cite: Citation,
    pub options: Vec<Choice>,
    pub now: fn(&WoodStock) -> String,
    pub put: fn(&mut WoodStock, &str),
}

pub fn wood_boxes() -> Vec<WoodBox> {
    vec![
        WoodBox {
            field: "species",
            label: "Lumber species",
            summary: "Headers, sawn beams, joists, rafters, posts and studs.",
            cite: Citation::new("NDS Supplement", "Table 4A", "Reference design values, dimension lumber"),
            options: choices(ses_wood::lumber::species_choices()),
            now: |w| w.species.id().into(),
            put: |w, v| {
                if let Some(s) = Species::ALL.into_iter().find(|s| s.id() == v) {
                    w.species = s;
                }
            },
        },
        WoodBox {
            field: "grade",
            label: "Lumber grade",
            summary: "SES reads each size's own table: 2x to 4x lumber from Table 4A, 5x5 and larger from Table 4D, where the same grade has other values.",
            cite: Citation::new("NDS Supplement", "Table 4D", "Reference design values, timbers"),
            options: choices(WoodStock::GRADES.iter().map(|g| (g.id(), g.name()))),
            now: |w| w.grade.id().into(),
            put: |w, v| {
                if let Some(g) = WoodStock::GRADES.into_iter().find(|g| g.id() == v) {
                    w.grade = g;
                }
            },
        },
        WoodBox {
            field: "glulam",
            label: "Glulam beams",
            summary: "The combination glulam beams start from.",
            cite: Citation::new("NDS Supplement", "Table 5A", "Reference design values, glulam"),
            options: choices(products::glulams().iter().map(|p| (p.key.clone(), p.label.clone()))),
            now: |w| w.glulam.clone(),
            put: |w, v| w.glulam = v.into(),
        },
        WoodBox {
            field: "lvl",
            label: "LVL beams",
            summary: "The product LVL beams and headers start from. Values are the maker's.",
            cite: Citation::new("NDS", "8.2", "Reference design values, structural composite lumber"),
            options: choices(WoodStock::lvls()),
            now: |w| w.lvl.clone(),
            put: |w, v| w.lvl = v.into(),
        },
    ]
}

/// A number a sheet starts with. `None`: left blank.
pub struct StartBox {
    pub field: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub summary: &'static str,
    pub cite: Option<Citation>,
    /// Shown while it is blank; empty for a box that may not be.
    pub blank: &'static str,
    pub now: fn(&SheetStarts) -> Option<f64>,
    pub put: fn(&mut SheetStarts, Option<f64>),
}

pub fn start_boxes() -> Vec<StartBox> {
    let table = || Some(Citation::new("IBC", "Table 1604.3", "Deflection limits"));
    macro_rules! limit {
        ($field:ident, $label:expr, $summary:expr) => {
            StartBox {
                field: stringify!($field),
                label: $label,
                unit: "",
                summary: $summary,
                cite: table(),
                blank: "",
                now: |s| Some(s.$field),
                put: |s, v| {
                    if let Some(v) = v {
                        s.$field = v;
                    }
                },
            }
        };
    }
    macro_rules! dead {
        ($field:ident, $label:expr, $summary:expr) => {
            StartBox { field: stringify!($field), label: $label, unit: "psf", summary: $summary, cite: None, blank: "type it on the job", now: |s| s.$field, put: |s, v| s.$field = v }
        };
    }
    vec![
        limit!(floor_live_limit, "Floors and beams, live load, L over", "Joists, beams and headers. 360 is the most deflection the code allows a floor; 480 makes a stiffer one."),
        limit!(floor_total_limit, "Floors and beams, total load, L over", "Under dead and live load together. The code's limit for a floor is 240."),
        limit!(roof_live_limit, "Rafters, live or snow load, L over", "The code asks for 360 over a plaster ceiling, 240 over any other and 180 with none."),
        limit!(roof_total_limit, "Rafters, total load, L over", "The code asks for 240 over a plaster ceiling, 180 over any other and 120 with none."),
        limit!(wall_limit, "Exterior walls, wind, h over", "The code asks for 360 behind plaster or stucco, 240 behind other brittle finishes and 120 behind flexible ones. Brick veneer usually wants more."),
        dead!(roof_dead_psf, "Roof dead load", "Of the roof surface and new truss and rafter sheets."),
        dead!(floor_dead_psf, "Floor dead load", "Of the floor surfaces and new joist sheets."),
        dead!(deck_dead_psf, "Deck dead load", "Of the deck surface."),
        dead!(wall_dead_psf, "Exterior wall dead load", "Per square foot of wall: the wall surface and new stud sheets."),
    ]
}

/// A choice a sheet starts with.
pub struct StartPick {
    pub field: &'static str,
    pub label: &'static str,
    pub summary: &'static str,
    pub options: Vec<Choice>,
    pub now: fn(&SheetStarts) -> String,
    pub put: fn(&mut SheetStarts, &str),
}

pub fn start_picks() -> Vec<StartPick> {
    use ses_wood::shearwall::HoldownKind;
    let spacings = || choices(SPACINGS.iter().map(|s| (s.to_string(), format!("{s} in. on centre"))));
    macro_rules! spacing {
        ($field:ident, $label:expr, $summary:expr) => {
            StartPick {
                field: stringify!($field),
                label: $label,
                summary: $summary,
                options: spacings(),
                now: |s| s.$field.to_string(),
                put: |s, v| {
                    if let Ok(v) = v.parse() {
                        s.$field = v;
                    }
                },
            }
        };
    }
    vec![
        spacing!(stud_spacing_in, "Stud spacing", "Exterior wall sheets. Each still checks its own studs."),
        spacing!(joist_spacing_in, "Joist spacing", "Floor joist sheets."),
        spacing!(roof_spacing_in, "Truss and rafter spacing", "Roof framing sheets."),
        StartPick {
            field: "holdown",
            label: "Usual hold-down",
            summary: "The kind a new shear wall sheet looks in. The sheet still picks the lightest model of it that holds.",
            options: choices([("cast_strap", "Strap cast in the concrete"), ("rim_strap", "Cast-in strap past a rim joist"), ("screwed", "Bracket screwed to the post")]),
            now: |s| {
                match s.holdown {
                    HoldownKind::CastStrap => "cast_strap",
                    HoldownKind::RimStrap => "rim_strap",
                    HoldownKind::Screwed => "screwed",
                }
                .into()
            },
            put: |s, v| {
                s.holdown = match v {
                    "rim_strap" => HoldownKind::RimStrap,
                    "screwed" => HoldownKind::Screwed,
                    _ => HoldownKind::CastStrap,
                }
            },
        },
    ]
}

/// The boxes of a [`SheetStarts`], for the office and for one project.
/// `on_typed` hears each number as it is typed, `on_done` when it is left.
#[component]
pub fn StartBoxes(starts: SheetStarts, on_change: EventHandler<SheetStarts>, on_typed: EventHandler<SheetStarts>, on_done: EventHandler<()>) -> Element {
    // Handlers write on what is typed so far, not on what was drawn last.
    let mut live = use_signal(|| starts.clone());
    if *live.peek() != starts {
        live.set(starts.clone());
    }
    rsx! {
        Inputs {
            for b in start_boxes() {
                EngineerInput {
                    key: "{b.field}",
                    label: b.label,
                    unit: b.unit,
                    value: (b.now)(&starts),
                    optional: !b.blank.is_empty(),
                    placeholder: b.blank.to_string(),
                    summary: b.summary,
                    refs: b.cite.clone().into_iter().collect::<Vec<_>>(),
                    on_value: move |v: Option<f64>| {
                        let mut s = live.peek().clone();
                        (b.put)(&mut s, v);
                        live.set(s.clone());
                        on_typed.call(s);
                    },
                    on_commit: move |_| on_done.call(()),
                }
            }
            for b in start_picks() {
                EngineerInput {
                    key: "{b.field}",
                    label: b.label,
                    choice: Some((b.now)(&starts)),
                    choices: b.options.clone(),
                    summary: b.summary,
                    on_choice: move |v: String| {
                        let mut s = live.peek().clone();
                        (b.put)(&mut s, &v);
                        live.set(s.clone());
                        on_change.call(s);
                    },
                }
            }
        }
    }
}

#[component]
pub fn OfficeDefaultsPage() -> Element {
    let me = use_principal();
    let doc = use_office_defaults();
    rsx! {
        Suite {
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Office",
                        RibbonLink { to: PATH.to_string(), label: "Office defaults", active: true }
                        RibbonLink { to: "/analysis".to_string(), label: "Back to analysis", active: false }
                    }
                }
            },
            Stage {
                Page {
                    title: "Office defaults",
                    subtitle: "What every new project starts with. Everyone in the office shares this page.".to_string(),
                    if let Some(doc) = doc {
                        if doc.get().is_some() {
                            Boxes { doc, can_edit: me.can_run_analysis() }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Boxes(doc: Doc<OfficeDefaultsDto>, can_edit: bool) -> Element {
    let form = use_doc_form(doc);
    let mut value = form.value;
    let generation = use_page_generation();
    let now = value();
    let problem = now.defaults.problem();
    // A number half typed is not sent: it is saved once it is in range.
    let commit = move || {
        if value.peek().defaults.problem().is_none() {
            form.commit();
        }
    };
    let mut change = move |set: &dyn Fn(&mut OfficeDefaults)| {
        value.with_mut(|d| set(&mut d.defaults));
        commit();
        bump_generation(generation);
    };
    rsx! {
        Commands {
            {doc.status_bar()}
            if now.defaults != OfficeDefaults::default() {
                Button { disabled: !can_edit, onclick: move |_| change(&|d| *d = OfficeDefaults::default()), "Back to what SES ships with" }
            }
        }
        Banner { tone: Tone::Info,
            message: "A change here reaches projects made from now on. Projects already made keep the values they started with, so a finished calc package never changes. Any project can change its own on Building criteria, and any sheet can change its own again.".to_string()
        }
        if !can_edit {
            Banner { tone: Tone::Warn, message: "Only engineers change these.".to_string() }
        }
        if let Some(why) = problem {
            Banner { tone: Tone::Bad, message: format!("Not saved yet. {why}") }
        }
        fieldset { disabled: !can_edit, style: "border:0;padding:0;margin:0;min-width:0",
            Pod { title: "Materials", note: if now.by.is_empty() { "What SES ships with. Nobody has changed it.".to_string() } else { format!("Last changed by {}.", now.by) },
                Inputs {
                    for b in wood_boxes() {
                        EngineerInput {
                            key: "{b.field}",
                            label: b.label,
                            choice: Some((b.now)(&now.defaults.wood)),
                            choices: b.options.clone(),
                            summary: b.summary,
                            refs: vec![b.cite.clone()],
                            on_choice: move |v: String| change(&|d| (b.put)(&mut d.wood, &v)),
                        }
                    }
                    EngineerInput { label: "Concrete f′c", unit: "psi", value: Some(now.defaults.concrete_fc_psi),
                        summary: "Footings, foundation walls and concrete members.",
                        refs: vec![Citation::new("ACI 318", "Table 19.2.1.1", "Limits for f′c")],
                        on_value: move |v: Option<f64>| if let Some(v) = v { value.with_mut(|d| d.defaults.concrete_fc_psi = v) },
                        on_commit: move |_| commit() }
                    EngineerInput { label: "Reinforcement fy", unit: "psi", value: Some(now.defaults.rebar_fy_psi),
                        summary: "60,000 psi is Grade 60.",
                        refs: vec![Citation::new("ACI 318", "Table 20.2.2.4(a)", "Nonprestressed deformed reinforcement")],
                        on_value: move |v: Option<f64>| if let Some(v) = v { value.with_mut(|d| d.defaults.rebar_fy_psi = v) },
                        on_commit: move |_| commit() }
                }
            }
            Pod { title: "Code edition",
                Inputs {
                    EngineerInput {
                        label: "Adopted code",
                        choice: Some(now.defaults.adoption.id().to_string()),
                        choices: super::design_criteria::adoption_choices(),
                        summary: "The edition a new project opens on. A project under way changes its own on Site criteria. The place that adopts the code has the last word.",
                        on_choice: move |v: String| change(&|d| d.adoption = Adoption::from_id(&v)),
                    }
                }
            }
            Pod { title: "What a new sheet starts with",
                p { class: "muted", "Written once, when a sheet is made. It is the sheet's own from then on, so a change here or on the project never moves a sheet that exists." }
                StartBoxes {
                    starts: now.defaults.sheets.clone(),
                    on_change: move |s: SheetStarts| change(&|d| d.sheets = s.clone()),
                    on_typed: move |s: SheetStarts| value.with_mut(|d| d.defaults.sheets = s),
                    on_done: move |_| commit(),
                }
            }
        }
        Pod { title: "Not here, on purpose",
            p { class: "muted", "Snow, wind speed, seismic values, soil bearing and frost depth depend on the address. They are looked up or typed on each project's Site criteria, so one job's site can never slip into another." }
        }
    }
}
