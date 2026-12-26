//! The seismic sheet's story table: the levels of the building (name and
//! height above the base) and, under each, the components that weigh on it
//! (a Building loads surface, or a typed psf) times the area typed for it.
//! The way aj's story-weight spreadsheet works, with the code's 12.7.2
//! shares (roof snow, partitions, storage) added per component. Each row
//! and level is a graph node on the server; the component is a link.

use dioxus::prelude::*;
use ses_calc::sketch::View;
use ses_criteria::seismic_input_views::paths;
use ses_criteria::{ItemWeight, StoryItem, StoryLevel, SurfaceKind};
use ses_ui::{Button, Choice, Citation, Commands, EngineerInput, Wide, bump_generation};

use super::criteria_save::ProjectCriteriaSave;
use super::pictured::{At, Figures, Lit};

pub const STORY_CSS: &str = r#"
.story-level { margin: 10px 0 4px; display: flex; align-items: baseline; gap: 8px; }
.story-level h4 { margin: 0; font-size: 14px; }
.story-level .muted { font-size: 12px; }
.story-table td.read { color: var(--muted, #666); }
"#;

fn fmt_num(v: f64) -> String {
    // An empty sum is -0.
    let v = v + 0.0;
    if (v - v.round()).abs() < 1e-9 {
        format!("{v:.0}")
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

/// The next free id with `prefix` (`l3`, `i12`).
fn next_id<'a>(prefix: char, ids: impl Iterator<Item = &'a str>) -> String {
    let n = ids.filter_map(|id| id.strip_prefix(prefix).and_then(|s| s.parse::<u32>().ok())).max().unwrap_or(0) + 1;
    format!("{prefix}{n}")
}

fn kind_group(k: SurfaceKind) -> &'static str {
    match k {
        SurfaceKind::Roof => "Roofs",
        SurfaceKind::Wall => "Walls",
        SurfaceKind::Floor => "Floors",
        _ => "Other surfaces",
    }
}

/// The component dropdown: every Building loads surface, then a typed psf.
fn component_choices(c: &ses_criteria::DesignCriteria, snow_psf: f64, partition_psf: f64) -> Vec<Choice> {
    let mut list: Vec<&ses_criteria::BuildingSurface> = c.surfaces.iter().collect();
    list.sort_by_key(|s| (kind_group(s.kind), s.name.clone()));
    let mut out: Vec<Choice> = list
        .into_iter()
        .map(|s| {
            let extra = match s.kind {
                SurfaceKind::Roof if snow_psf > 0.0 => format!(" + roof snow {} psf (12.7.2 item 4)", fmt_num(snow_psf)),
                SurfaceKind::Roof => " (roof snow is not in W at this pf)".to_string(),
                SurfaceKind::Floor if partition_psf > 0.0 => format!(" + partitions {} psf (12.7.2 item 2)", fmt_num(partition_psf)),
                _ => String::new(),
            };
            Choice::new(s.id.clone(), s.name.clone())
                .about(format!("{}: dead {} psf{extra}, from Building loads.", s.kind.label(), fmt_num(s.dead_psf)))
                .group(kind_group(s.kind))
        })
        .collect();
    out.push(
        Choice::new("", "Typed psf")
            .about("Type the psf yourself: permanent equipment, landscaping, a weight that is not a Building loads surface (12.7.2 items 3 and 5).")
            .group("Other"),
    );
    out
}

#[component]
pub fn StoryTable(save: ProjectCriteriaSave, generation: Signal<u64>, rows: Vec<ItemWeight>, snow_psf: f64, partition_psf: f64, pictures: Vec<(String, View)>, lit: Lit) -> Element {
    let c = save.criteria();
    let sb = c.seismic_building.clone();
    let choices = component_choices(&c, snow_psf, partition_psf);
    let row_of = |id: &str| rows.iter().find(|r| r.id == id).cloned();
    let edit = move |f: Box<dyn FnOnce(&mut ses_criteria::SeismicBuildingCriteria)>| {
        save.edit(|cr| f(&mut cr.seismic_building));
        bump_generation(generation);
    };

    rsx! {
        style { {STORY_CSS} }
        Commands {
            Button {
                onclick: move |_| {
                    edit(Box::new(|sb| {
                        let id = next_id('l', sb.levels.iter().map(|l| l.id.as_str()));
                        let top = sb.levels.iter().filter_map(|l| l.elevation_ft).fold(0.0_f64, f64::max);
                        let n = sb.levels.len() + 1;
                        sb.levels.push(StoryLevel { id, name: format!("Level {n}"), elevation_ft: Some(top + 10.0) });
                    }));
                    save.save_now();
                },
                "Add level"
            }
        }
        if sb.levels.is_empty() {
            p { class: "muted", "Add a level for each diaphragm (roof, floors), with its height above the base. Then add the components that weigh on it." }
        }
        for (li, level) in sb.levels.iter().enumerate() {
            div { key: "{level.id}",
                {
                    let level_id = level.id.clone();
                    let total: f64 = rows.iter().filter(|r| r.level == level.id && r.in_w).map(|r| r.weight_kips()).sum();
                    let picture: Vec<View> = pictures.iter().filter(|(id, _)| *id == level.id).map(|(_, v)| v.clone()).collect();
                    let title = if level.name.is_empty() { format!("Level {}", li + 1) } else { level.name.clone() };
                    rsx! {
                        div { class: "story-level",
                            h4 { "{title}" }
                            span { class: "muted", "wx = {fmt_num(total)} kips" }
                        }
                        // What weighs here, right over the rows it is typed in.
                        if !picture.is_empty() {
                            div { class: "seis-level", Figures { views: picture, lit } }
                        }
                        Wide {
                            table { class: "weight-table story-table",
                                thead {
                                    tr {
                                        th { "Level name" }
                                        th { class: "num", "Height above base hx" }
                                        th { "" }
                                    }
                                }
                                tbody {
                                    tr {
                                        td {
                                            At { path: paths::level(li), lit, EngineerInput {
                                                compact: true,
                                                live: false,
                                                text: level.name.clone(),
                                                summary: "What the level is (Roof, Second floor). Shown on the forces.",
                                                on_text: move |v: String| {
                                                    edit(Box::new(move |sb| {
                                                        if let Some(l) = sb.levels.get_mut(li) {
                                                            l.name = v;
                                                        }
                                                    }));
                                                    save.save_now();
                                                },
                                            } }
                                        }
                                        td { class: "num",
                                            At { path: paths::height(li), lit, EngineerInput {
                                                compact: true,
                                                optional: true,
                                                unit: "ft",
                                                value: level.elevation_ft,
                                                summary: "hx: the level's height above the base, used in Cvx = wx hx^k / Σ wi hi^k. A level at the base (0) is left out of W.",
                                                refs: vec![Citation::new("ASCE 7", "12.8.3", "Vertical distribution of seismic forces")],
                                                uses: save.uses(&format!("/seismic_building/levels/{li}/elevation_ft")),
                                                on_value: move |v: Option<f64>| {
                                                    edit(Box::new(move |sb| {
                                                        if let Some(l) = sb.levels.get_mut(li) {
                                                            l.elevation_ft = v;
                                                        }
                                                    }));
                                                },
                                            } }
                                        }
                                        td {
                                            Button {
                                                small: true,
                                                ghost: true,
                                                onclick: {
                                                    let level_id = level_id.clone();
                                                    move |_| {
                                                        let level_id = level_id.clone();
                                                        edit(Box::new(move |sb| {
                                                            sb.levels.retain(|l| l.id != level_id);
                                                            sb.items.retain(|i| i.level != level_id);
                                                        }));
                                                        save.save_now();
                                                    }
                                                },
                                                "Remove level"
                                            }
                                        }
                                    }
                                }
                            }
                            table { class: "weight-table story-table",
                                thead {
                                    tr {
                                        th { "Component" }
                                        th { "Note" }
                                        th { class: "num", "Area (ft²)" }
                                        th { class: "num", "Typed psf" }
                                        th { "Storage" }
                                        th { class: "num", "Seismic psf" }
                                        th { class: "num", "Weight (kips)" }
                                        th { "" }
                                    }
                                }
                                tbody {
                                    for (i, item) in sb.items.iter().enumerate().filter(|(_, it)| it.level == level.id) {
                                        {
                                            let row = row_of(&item.id);
                                            let surface_kind = item.surface.as_deref().and_then(|id| c.surfaces.iter().find(|s| s.id == id)).map(|s| s.kind);
                                            let typed = item.surface.is_none();
                                            let item_id = item.id.clone();
                                            rsx! {
                                                tr { key: "{item.id}", class: if row.as_ref().is_some_and(|r| r.in_w) { "" } else { "out" },
                                                    td {
                                                        At { path: format!("{}/surface", paths::item(i)), lit, EngineerInput {
                                                            compact: true,
                                                            choice: Some(item.surface.clone().unwrap_or_default()),
                                                            choices: choices.clone(),
                                                            summary: "The component whose loads weigh here. Its seismic psf is its Building loads dead load plus what 12.7.2 adds for its kind.",
                                                            refs: vec![Citation::new("ASCE 7", "12.7.2", "Effective seismic weight")],
                                                            uses: save.uses_choice(&format!("/seismic_building/items/{i}/surface"), &choices),
                                                            on_choice: move |v: String| {
                                                                edit(Box::new(move |sb| {
                                                                    if let Some(it) = sb.items.get_mut(i) {
                                                                        it.surface = (!v.is_empty()).then_some(v);
                                                                    }
                                                                }));
                                                                save.save_now();
                                                            },
                                                        } }
                                                    }
                                                    td {
                                                        At { path: format!("{}/name", paths::item(i)), lit, EngineerInput {
                                                            compact: true,
                                                            live: false,
                                                            text: item.name.clone(),
                                                            placeholder: "e.g. back main roof",
                                                            on_text: move |v: String| {
                                                                edit(Box::new(move |sb| {
                                                                    if let Some(it) = sb.items.get_mut(i) {
                                                                        it.name = v;
                                                                    }
                                                                }));
                                                                save.save_now();
                                                            },
                                                        } }
                                                    }
                                                    td { class: "num",
                                                        At { path: paths::item(i), lit, EngineerInput {
                                                            compact: true,
                                                            optional: true,
                                                            unit: "ft²",
                                                            value: item.area_ft2,
                                                            summary: "Tributary area at this level. A wall: its length times the height that goes to this level (half the story above and half below). Type it as a sum or product, like 30*20.",
                                                            uses: save.uses(&format!("/seismic_building/items/{i}/area_ft2")),
                                                            on_value: move |v: Option<f64>| {
                                                                edit(Box::new(move |sb| {
                                                                    if let Some(it) = sb.items.get_mut(i) {
                                                                        it.area_ft2 = v;
                                                                    }
                                                                }));
                                                            },
                                                        } }
                                                    }
                                                    td { class: "num",
                                                        if typed {
                                                            At { path: format!("{}/psf", paths::item(i)), lit, EngineerInput {
                                                                compact: true,
                                                                optional: true,
                                                                unit: "psf",
                                                                value: item.psf,
                                                                summary: "The weight per square foot of this row, typed (no 12.7.2 shares are added to it).",
                                                                uses: save.uses(&format!("/seismic_building/items/{i}/psf")),
                                                                on_value: move |v: Option<f64>| {
                                                                    edit(Box::new(move |sb| {
                                                                        if let Some(it) = sb.items.get_mut(i) {
                                                                            it.psf = v;
                                                                        }
                                                                    }));
                                                                },
                                                            } }
                                                        } else {
                                                            span { class: "muted", "—" }
                                                        }
                                                    }
                                                    td {
                                                        if matches!(surface_kind, Some(k) if k != SurfaceKind::Roof && k != SurfaceKind::Wall) {
                                                            input {
                                                                r#type: "checkbox",
                                                                checked: item.storage,
                                                                title: "A storage area: 25% of its floor live load joins W (12.7.2 item 1). Leave it off where storage is at most 5% of the level's weight, and in public garages and open parking.",
                                                                onchange: move |e: Event<FormData>| {
                                                                    let on = e.checked();
                                                                    edit(Box::new(move |sb| {
                                                                        if let Some(it) = sb.items.get_mut(i) {
                                                                            it.storage = on;
                                                                        }
                                                                    }));
                                                                    save.save_now();
                                                                },
                                                            }
                                                        }
                                                    }
                                                    td { class: "num read",
                                                        match &row {
                                                            Some(r) => rsx! {
                                                                span { title: "{r.breakdown()}", "{fmt_num(r.psf())}" }
                                                            },
                                                            None => rsx! { "—" },
                                                        }
                                                    }
                                                    td { class: "num read",
                                                        match &row {
                                                            Some(r) if r.in_w => rsx! { "{fmt_num(r.weight_kips())}" },
                                                            Some(r) => rsx! { span { class: "muted", "not in W: {r.why_out}" } },
                                                            None => rsx! { "—" },
                                                        }
                                                    }
                                                    td {
                                                        Button {
                                                            small: true,
                                                            ghost: true,
                                                            onclick: {
                                                                let item_id = item_id.clone();
                                                                move |_| {
                                                                    let item_id = item_id.clone();
                                                                    edit(Box::new(move |sb| sb.items.retain(|it| it.id != item_id)));
                                                                    save.save_now();
                                                                }
                                                            },
                                                            "Remove"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Commands {
                            Button {
                                small: true,
                                onclick: {
                                    let level_id = level_id.clone();
                                    move |_| {
                                        let level_id = level_id.clone();
                                        edit(Box::new(move |sb| {
                                            let id = next_id('i', sb.items.iter().map(|i| i.id.as_str()));
                                            // New rows go after the level's last row.
                                            let at = sb.items.iter().rposition(|i| i.level == level_id).map_or(sb.items.len(), |p| p + 1);
                                            sb.items.insert(at, StoryItem { id, level: level_id, ..StoryItem::default() });
                                        }));
                                        save.save_now();
                                    }
                                },
                                "Add component"
                            }
                        }
                    }
                }
            }
        }
    }
}
