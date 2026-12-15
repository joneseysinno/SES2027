//! The Engineering department's branch of the project tree.

use dioxus::prelude::*;
use ses_ui::{TreeEmpty, TreeGroup, TreeLeaf, project_path, use_get};
use crate::groups::SheetGroup;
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

/// `current` is the open path: it highlights the open row and refetches the
/// runs when the person moves around (after saving a run, say).
#[component]
pub fn EngineeringTree(project: ReadSignal<String>, current: ReadSignal<String>) -> Element {
    let tick = try_use_context::<AnalysisTreeTick>().map(|t| t.0);
    // Any save the change feed announces (a renamed sheet, say) refetches the
    // titles, so the tree follows a rename however it was saved.
    let store = try_use_context::<ses_ui::DocStore>();
    let runs = use_get::<Vec<RunDto>>(move || {
        let _ = current();
        if let Some(t) = tick {
            let _ = t();
        }
        if let Some(s) = &store {
            let _ = s.changes();
        }
        client::project_runs(project())
    });

    let base = project_path(&project(), "engineering");
    let here = current();
    let criteria_leaves = [
        (ses_criteria::SITE_ID, "Site criteria"),
        (ses_criteria::BUILDING_CRITERIA_ID, "Building criteria"),
        (ses_criteria::SNOW_ID, "Roof snow"),
        (ses_criteria::SEISMIC_BUILDING_ID, "Seismic (building)"),
        (ses_criteria::WIND_BUILDING_ID, "Wind (MWFRS)"),
        (ses_criteria::WIND_CC_ID, "Wind (C&C)"),
        (ses_criteria::BUILDING_LOADS_ID, "Building loads"),
    ];

    rsx! {
        TreeLeaf { to: base.clone(), label: "Engineering home", current: here.clone() }
        TreeLeaf { to: format!("{base}/{}", crate::member_sheets::ID), label: "Member sheets", current: here.clone() }
        TreeLeaf { to: format!("{base}/{}", crate::alternates::ID), label: "Schedules", current: here.clone() }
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
                                            label: leaf_label(r),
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

/// Title, with a word when the stored result needs attention.
fn leaf_label(r: &RunDto) -> String {
    let title = if r.title.is_empty() { r.calculator_name.clone() } else { r.title.clone() };
    if r.issued_at.is_some() {
        format!("{title} · issued")
    } else if r.needs_upgrade {
        format!("{title} · upgrade")
    } else if r.stale {
        format!("{title} · stale")
    } else {
        title
    }
}

fn calculator_group(id: &str) -> Option<SheetGroup> {
    crate::groups::group_of(id)
}
