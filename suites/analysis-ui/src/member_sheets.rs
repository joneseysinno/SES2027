//! Member sheets (ADR 0049): one analysis sheet per group of alike members.
//!
//! The page shows the grouper's plan for the project (which members would
//! share which sheet, the worst number of each input and who governs it),
//! the project's sharing rule, and one command that makes the plan so. A
//! sheet's own page lists the members it covers ([`SheetCovers`]).

use dioxus::prelude::*;
use ses_calc_store::client as calc;
use ses_calc_store::dto::*;
use ses_ports::NodeRef;
use suite_analysis::dto::{SystemCheckDto, SystemDto};
use ses_ui::{
    Badge, Banner, Button, Commands, Doc, DocForm, DocSpec, EmptyState, EngineerInput, Inputs,
    Page, Pod, Stored, Tone, Wide, show, use_action, use_api, use_doc, use_doc_form, use_get,
    use_project_scope,
};

use crate::run_path;

/// The page id under Engineering (`/projects/:id/engineering/member-sheets`).
pub const ID: &str = "member-sheets";

fn rule_spec(project: String) -> DocSpec<SheetRuleDto> {
    let p2 = project.clone();
    DocSpec::new(
        move |api| {
            let project = project.clone();
            async move {
                let s: SheetRuleState = api.get(&calc::sheet_rule(&project)).await?;
                Ok(Stored {
                    doc: s.rule,
                    revision: s.revision,
                })
            }
        },
        move |api, rule: SheetRuleDto, revision| {
            let project = p2.clone();
            async move {
                let s = calc::save_sheet_rule(&api, &project, revision, &rule).await?;
                Ok(Stored {
                    doc: s.rule,
                    revision: s.revision,
                })
            }
        },
    )
}

fn number(v: f64, unit: &str) -> String {
    let t = if v.abs() >= 100.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    };
    if unit.is_empty() { t } else { format!("{t} {unit}") }
}

/// `/span_ft` reads "span"; `/loads axial` reads "loads axial".
fn input_word(input: &str) -> String {
    let s = input.trim_start_matches('/');
    let (head, rest) = s.split_once(' ').unwrap_or((s, ""));
    let head = head
        .rsplit('/')
        .next()
        .unwrap_or(head)
        .trim_end_matches("_ft")
        .trim_end_matches("_in")
        .trim_end_matches("_lb")
        .replace('_', " ");
    if rest.is_empty() { head } else { format!("{head} {rest}") }
}

fn change_badge(c: SheetChange) -> (String, Tone) {
    match c {
        SheetChange::New => ("new".into(), Tone::Ok),
        SheetChange::Keep => ("kept".into(), Tone::Neutral),
        SheetChange::Change => ("members change".into(), Tone::Warn),
    }
}

/// The Member sheets page of a project.
#[component]
pub fn MemberSheetsWorkbench() -> Element {
    let Some(scope) = use_project_scope() else {
        return rsx! {
            Page { title: "Member sheets",
                EmptyState { message: "Open a project to group its members into sheets." }
            }
        };
    };
    let project = scope();
    rsx! { MemberSheets { key: "{project}", project } }
}

#[component]
fn MemberSheets(project: String) -> Element {
    let api = use_api();
    let action = use_action();
    let scope = use_project_scope();
    let tree = try_use_context::<crate::tree::AnalysisTreeTick>().map(|t| t.0);
    let store = try_use_context::<ses_ui::DocStore>();
    let p = project.clone();
    let rule = use_doc(Some(ses_calc_store::keys::sheet_rule(&project)), move || rule_spec(p));
    let p = project.clone();
    // Any save the change feed announces (the rule, a member, a sheet)
    // re-plans.
    let mut plan = use_get::<SheetPlanDto>(move || {
        if let Some(s) = &store {
            let _ = s.changes();
        }
        calc::sheets(&p)
    });
    let mut last = use_signal(|| None::<SheetRunDto>);

    let make = {
        let api = api.clone();
        let project = project.clone();
        move |_| {
            let api = api.clone();
            let project = project.clone();
            action.run(async move {
                let run = calc::make_sheets(&api, &project).await?;
                last.set(Some(run));
                plan.restart();
                crate::tree::bump_analysis_tree(tree);
                Ok(())
            });
        }
    };

    rsx! {
        Page {
            title: "Member sheets",
            subtitle: "One analysis sheet for each group of alike members. A sheet is fed the worst number of every member it covers.".to_string(),
            notices: rsx! { {action.error()} },
            Pod { title: "Sharing rule", collapsible: true, stack: true,
                note: "A member shares a sheet when each of its numbers is within the tolerance of the group's worst number, so no member is designed for more than that above what it needs. Same method, role, kind and properties (except the ignored ones) are always required.".to_string(),
                match rule {
                    Some(doc) if doc.get().is_some() => rsx! {
                        Commands { {doc.status_bar()} }
                        RuleForm { doc }
                    },
                    _ => rsx! { EmptyState { message: "Loading the rule…" } },
                }
            }
            Systems { project: project.clone() }
            {show(plan, move |plan| {
                let members: usize = plan.sheets.iter().map(|s| s.members.len()).sum();
                let new = plan.sheets.iter().filter(|s| s.change == SheetChange::New).count();
                let moved = plan.sheets.iter().filter(|s| s.change == SheetChange::Change).count();
                let summary = format!(
                    "{} sheets for {} members: {} new, {} change members, {} kept as they are{}.",
                    plan.sheets.len(),
                    members,
                    new,
                    moved,
                    plan.sheets.len() - new - moved,
                    if plan.retire.is_empty() { String::new() } else { format!(", {} retired", plan.retire.len()) },
                );
                let settled = plan.settled();
                let make = make.clone();
                rsx! {
                    div { class: "page-dock",
                        Commands {
                            Button { primary: true, icon: "check", disabled: settled || action.busy(), busy: action.busy(),
                                onclick: make,
                                if settled { "Sheets are up to date" } else { "Make sheets" }
                            }
                        }
                    }
                    Pod { title: "Sheets", collapsible: true, stack: true,
                        note: summary,
                        if let Some(run) = last() {
                            Banner { tone: if run.failed.is_empty() { Tone::Ok } else { Tone::Warn },
                                message: format!(
                                    "Made {}, moved {}, retired {} sheets in {} pass{}.{}",
                                    run.created.len(), run.changed.len(), run.retired.len(), run.passes,
                                    if run.passes == 1 { "" } else { "es" },
                                    run.failed.iter().map(|(t, e)| format!(" {t}: {e}")).collect::<String>()
                                ) }
                        }
                        if plan.sheets.is_empty() {
                            EmptyState { message: "No member plays a role that a method checks yet. Apply a type to a wall, roof or floor in Drafting to make check slots." }
                        }
                        for (i, s) in plan.sheets.iter().enumerate() {
                            PlannedSheet { key: "{i}", sheet: s.clone(), scope }
                        }
                    }
                    if !plan.pinned.is_empty() {
                        Pod { title: "Left alone", collapsible: true, stack: true,
                            note: "These members have a sheet made by hand, or an issued sheet. The grouper never moves them; delete or reopen that sheet to let it group them.".to_string(),
                            Wide {
                                table { class: "compact",
                                    thead { tr { th { "Member" } th { "Role" } th { "Why" } th { "" } } }
                                    tbody {
                                        for p in plan.pinned.iter() {
                                            tr { key: "{p.thing}-{p.role}",
                                                td { "{p.name}" }
                                                td { "{p.role.trim_start_matches('$')}" }
                                                td { "{p.why}" }
                                                td { Link { to: run_path(scope, &p.check.to_string()), "Open sheet" } }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !plan.unread.is_empty() {
                        Pod { title: "Could not read", collapsible: true, stack: true,
                            note: "These members need a sheet, but a number their role is fed with could not be read from the building. Fix the drawing and they are grouped next time.".to_string(),
                            Wide {
                                table { class: "compact",
                                    thead { tr { th { "Member" } th { "Role" } th { "Why" } } }
                                    tbody {
                                        for u in plan.unread.iter() {
                                            tr { key: "{u.thing}-{u.role}",
                                                td { "{u.name}" }
                                                td { "{u.role.trim_start_matches('$')}" }
                                                td { "{u.why}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            })}
        }
    }
}

/// What the drawn model puts in the bearing and lateral systems (ADR 0144),
/// each with the checks of it that are about that system.
#[component]
fn Systems(project: String) -> Element {
    let scope = use_project_scope();
    let api = use_api();
    let action = use_action();
    let tree = try_use_context::<crate::tree::AnalysisTreeTick>().map(|t| t.0);
    let store = try_use_context::<ses_ui::DocStore>();
    let pid = project.clone();
    let mut systems = use_get::<Vec<SystemDto>>(move || {
        if let Some(s) = &store {
            let _ = s.changes();
        }
        suite_analysis::client::project_systems(&project)
    });
    let start = move |_| {
        let (api, project) = (api.clone(), pid.clone());
        action.run(async move {
            // Some may have started before one failed, so read it either way.
            let done = suite_analysis::client::start_lateral_checks(&api, &project).await;
            systems.restart();
            crate::tree::bump_analysis_tree(tree);
            done.map(|_| ()).map_err(Into::into)
        });
    };
    show(systems, move |systems| rsx! {
        {action.error()}
        for s in systems.iter() {
            Pod { key: "{s.function.id()}", title: "{s.name} system", collapsible: true, stack: true,
                note: system_note(s),
                commands: rsx! {
                    if let n @ 1.. = s.things.iter().filter(|t| t.can_start).count() {
                        Button { disabled: action.busy(), busy: action.busy(), onclick: start.clone(),
                            if n == 1 { "Start 1 shear wall check" } else { "Start {n} shear wall checks" }
                        }
                        span { class: "muted", "Each wood wall gets its own sheet, with its length and height. You add the loads." }
                    }
                },
                if s.things.is_empty() {
                    EmptyState { message: "Nothing is in it yet. Pick a wall in the 3D model in Drafting and press {s.name} under Systems." }
                } else {
                    Wide {
                        table { class: "compact",
                            thead { tr { th { "Name" } th { "Checks" } } }
                            tbody {
                                for t in s.things.iter() {
                                    tr { key: "{t.thing}",
                                        td { "{t.name}" }
                                        td {
                                            if t.checks.is_empty() { span { class: "muted", "not checked yet" } }
                                            for c in t.checks.iter() {
                                                div { key: "{c.id}",
                                                    Link { to: run_path(scope, &c.id.to_string()), if c.title.is_empty() { "{c.method_name}" } else { "{c.title}" } }
                                                    " "
                                                    {check_badge(c)}
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    })
}

fn system_note(s: &SystemDto) -> String {
    let n = s.things.len();
    if n == 0 {
        return s.about.clone();
    }
    let open = s.things.iter().filter(|t| t.checks.is_empty()).count();
    let checked = if open == 0 { "all with a check".to_string() } else { format!("{open} not checked yet") };
    format!("{}. {n} in it, {checked}.", s.about)
}

fn check_badge(c: &SystemCheckDto) -> Element {
    if let Some(why) = &c.not_ready {
        return rsx! { Badge { text: why.clone(), tone: Tone::Warn } };
    }
    let (text, tone) = match (c.stale, c.passes) {
        (true, _) => ("out of date", Tone::Warn),
        (false, Some(true)) => ("passes", Tone::Ok),
        (false, Some(false)) => ("fails", Tone::Bad),
        (false, None) => ("no result", Tone::Neutral),
    };
    rsx! { Badge { text: text.to_string(), tone } }
}

#[component]
fn PlannedSheet(sheet: PlannedSheetDto, scope: Option<ReadSignal<String>>) -> Element {
    let (word, tone) = change_badge(sheet.change);
    let worst = sheet
        .envelope
        .iter()
        .map(|e| {
            format!(
                "{} {}{} ({})",
                input_word(&e.input),
                number(e.value, &e.unit),
                if e.lost { ", waits for upstream" } else { "" },
                e.governing_name
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let inputs: Vec<String> = sheet.envelope.iter().map(|e| e.input.clone()).collect();
    rsx! {
        div { class: "member-sheet",
            Commands {
                strong { "{sheet.title}" }
                Badge { text: sheet.method_name.clone() }
                Badge { text: word, tone }
                if let Some(id) = sheet.check {
                    Link { to: run_path(scope, &id.to_string()), "Open sheet" }
                }
            }
            div { class: "muted", "Fed the worst: {worst}" }
            Wide {
                table { class: "compact",
                    thead {
                        tr {
                            th { "Member" }
                            for i in inputs.iter() { th { key: "{i}", "{input_word(i)}" } }
                            th { "Governs" }
                        }
                    }
                    tbody {
                        for m in sheet.members.iter() {
                            tr { key: "{m.thing}",
                                td { if m.governs.is_empty() { "{m.name}" } else { strong { "{m.name}" } } }
                                for i in inputs.iter() {
                                    td { key: "{i}",
                                        {m.numbers.iter().find(|n| &n.input == i).map(|n| number(n.value, &n.unit)).unwrap_or_default()}
                                    }
                                }
                                td { {m.governs.iter().map(|g| input_word(g)).collect::<Vec<_>>().join(", ")} }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn RuleForm(doc: Doc<SheetRuleDto>) -> Element {
    let form = use_doc_form(doc);
    let mut value = form.value;
    let rule = value.read().clone();
    let mut ignore = use_signal(|| rule.ignore.join(", "));
    let mut new_input = use_signal(String::new);
    rsx! {
        Inputs {
            EngineerInput { label: "Tolerance".to_string(), unit: "%".to_string(), value: Some(rule.percent),
                on_value: move |v: Option<f64>| { value.with_mut(|r| r.percent = v.unwrap_or(0.0)); form.commit(); } }
            EngineerInput { label: "Or within".to_string(), unit: "input's unit".to_string(), value: Some(rule.absolute),
                on_value: move |v: Option<f64>| { value.with_mut(|r| r.absolute = v.unwrap_or(0.0)); form.commit(); } }
            EngineerInput { label: "Most members on a sheet (0 = no limit)".to_string(), integer: true, value: Some(rule.most as f64),
                on_value: move |v: Option<f64>| { value.with_mut(|r| r.most = v.unwrap_or(0.0).max(0.0) as u32); form.commit(); } }
            EngineerInput { label: "Properties that need not match".to_string(), text: ignore(),
                on_text: move |t: String| ignore.set(t),
                on_commit: move |_| {
                    let list: Vec<String> = ignore().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                    value.with_mut(|r| r.ignore = list);
                    form.commit();
                } }
        }
        Wide {
            table { class: "compact",
                thead { tr { th { "Input" } th { "Tolerance (%)" } th { "Or within" } th { "" } } }
                tbody {
                    for i in 0..rule.inputs.len() {
                        InputRow { key: "{i}", form, i }
                    }
                }
            }
        }
        Commands {
            EngineerInput { compact: true, text: new_input(), placeholder: "Input, such as /span_ft", on_text: move |t: String| new_input.set(t) }
            Button {
                disabled: new_input().trim().is_empty(),
                onclick: move |_| {
                    let input = new_input().trim().to_string();
                    value.with_mut(|r| r.inputs.push(InputToleranceDto { input, percent: r.percent, absolute: 0.0 }));
                    new_input.set(String::new());
                    form.commit();
                },
                "Give an input its own tolerance"
            }
        }
    }
}

#[component]
fn InputRow(form: DocForm<SheetRuleDto>, i: usize) -> Element {
    let mut value = form.value;
    let Some(row) = value.read().inputs.get(i).cloned() else { return rsx! {} };
    rsx! {
        tr {
            td { "{row.input}" }
            td { EngineerInput { compact: true, value: Some(row.percent),
                on_value: move |v: Option<f64>| { value.with_mut(|r| if let Some(x) = r.inputs.get_mut(i) { x.percent = v.unwrap_or(0.0) }); form.commit(); } } }
            td { EngineerInput { compact: true, value: Some(row.absolute),
                on_value: move |v: Option<f64>| { value.with_mut(|r| if let Some(x) = r.inputs.get_mut(i) { x.absolute = v.unwrap_or(0.0) }); form.commit(); } } }
            td { Button { small: true, danger: true,
                onclick: move |_| { value.with_mut(|r| { if i < r.inputs.len() { r.inputs.remove(i); } }); form.commit(); },
                "Remove" } }
        }
    }
}

/// On a sheet's own page: the members it covers, governing first, linked
/// back to Member sheets. Nothing when the sheet covers no members.
#[component]
pub fn SheetCovers(id: NodeRef) -> Element {
    let scope = use_project_scope();
    let covers = use_get::<CoversDto>(move || calc::covers(id));
    let Some(Ok(c)) = &*covers.read() else { return rsx! {} };
    if c.members.is_empty() {
        return rsx! {};
    }
    let names = c
        .members
        .iter()
        .map(|m| {
            if m.governs.is_empty() {
                m.name.clone()
            } else {
                format!(
                    "{} (governs {})",
                    m.name,
                    m.governs.iter().map(|g| input_word(g)).collect::<Vec<_>>().join(", ")
                )
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let word = if c.members.len() == 1 { "member" } else { "members" };
    let how = if c.grouped { "Grouped" } else { "Made by hand" };
    rsx! {
        div { class: "sheet-covers",
            Banner { tone: Tone::Neutral,
                message: format!("{how}: this sheet covers {} {word}: {names}.", c.members.len()) }
            if c.grouped {
                Link { to: crate::calculator_path(scope, ID), "Member sheets" }
            }
        }
    }
}
