//! The Engineering department's branch of the project tree.

use dioxus::prelude::*;
use ses_ui::{TreeEmpty, TreeGroup, TreeLeaf, project_path, use_get};
use suite_analysis::SheetGroup;
use suite_analysis::client;
use suite_analysis::dto::RunDto;

/// Bumped after a sheet create/update/delete so the engineering tree refetches.
#[derive(Clone, Copy)]
pub struct AnalysisTreeTick(pub Signal<u64>);

/// Provide a shared save tick for the project shell.
pub fn provide_analysis_tree_tick() -> AnalysisTreeTick {
    let tick = use_signal(|| 0u64);
    use_context_provider(|| AnalysisTreeTick(tick));
    AnalysisTreeTick(tick)
}

pub fn bump_analysis_tree(tick: Option<Signal<u64>>) {
    if let Some(mut tick) = tick {
        let next = tick.peek().saturating_add(1);
        tick.set(next);
    }
}

/// Bumped after design criteria saves so other sheets reload site values.
#[derive(Clone, Copy)]
pub struct CriteriaTick(pub Signal<u64>);

/// Provide a shared criteria tick for the project shell.
pub fn provide_criteria_tick() -> CriteriaTick {
    let tick = use_signal(|| 0u64);
    use_context_provider(|| CriteriaTick(tick));
    CriteriaTick(tick)
}

pub fn bump_criteria(tick: Option<Signal<u64>>) {
    if let Some(mut tick) = tick {
        let next = tick.peek().saturating_add(1);
        tick.set(next);
    }
}

/// `current` is the open path: it highlights the open row and refetches the
/// runs when the person moves around (after saving a run, say).
#[component]
pub fn EngineeringTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let tick = try_use_context::<AnalysisTreeTick>().map(|t| t.0);
    let runs = use_get::<Vec<RunDto>>(move || {
        let _ = current();
        if let Some(t) = tick {
            let _ = t();
        }
        client::project_runs(project())
    });

    let base = project_path(&project(), "engineering");
    let here = current();
    let criteria_leaves = [
        (ses_criteria::SITE_ID, "Site"),
        (ses_criteria::SEISMIC_ID, "Seismic"),
        (ses_criteria::SNOW_ID, "Snow"),
        (ses_criteria::WIND_SITE_ID, "Wind (site)"),
        (ses_criteria::WIND_BUILDING_ID, "Wind (building)"),
        (ses_criteria::BUILDING_LOADS_ID, "Building loads"),
    ];

    rsx! {
        TreeLeaf { to: base.clone(), label: "Engineering home", current: here.clone() }
        TreeGroup { label: SheetGroup::DesignCriteria.label().to_string() }
        for (id, label) in criteria_leaves {
            TreeLeaf {
                key: "{id}",
                to: format!("{base}/{id}"),
                label: label.to_string(),
                depth: 1,
                current: here.clone(),
            }
        }
        match &*runs.read() {
            Some(Ok(list)) => {
                rsx! {
                    for group in [SheetGroup::Gravity, SheetGroup::Lateral, SheetGroup::Foundation] {
                        {
                            let in_group: Vec<_> = list
                                .iter()
                                .filter(|r| calculator_group(&r.calculator) == Some(group))
                                .cloned()
                                .collect();
                            if in_group.is_empty() {
                                rsx! {}
                            } else {
                                rsx! {
                                    TreeGroup { label: group.label().to_string() }
                                    for r in in_group.iter() {
                                        TreeLeaf {
                                            key: "{r.id}",
                                            to: format!("{base}/runs/{}", r.id),
                                            label: if r.title.is_empty() {
                                                r.calculator_name.clone()
                                            } else {
                                                r.title.clone()
                                            },
                                            depth: 1,
                                            current: here.clone(),
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Some(Err(_)) => rsx! { TreeEmpty { message: "Could not load sheets" } },
            None => rsx! { TreeEmpty { message: "Loading…" } },
        }
    }
}

fn calculator_group(id: &str) -> Option<SheetGroup> {
    suite_analysis::find(id).ok().map(|c| c.group())
}
