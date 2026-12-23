//! What stands around a workflow: whose it is, its versions, the file it
//! travels in, and what past jobs say about it (ADR 0131).

use dioxus::prelude::*;
use ses_ui::{
    Action, Badge, Banner, Button, Choice, Commands, EmptyState, EngineerInput, Field, Fields, Pod, Tone,
    hours_minutes, show, use_api, use_get, use_principal, use_projects,
};
use suite_plan::client;
use suite_plan::dto::{
    Estimate, ExportDto, ImportPackage, Owner, ReplayJob, TemplateBody, TemplateDto,
    TemplateUpdate, TryWorkflow, WorkflowPackage,
};

use crate::flow::Changes;
use crate::widgets::plural;

pub(crate) fn owner_label(owner: Owner) -> &'static str {
    match owner {
        Owner::Company => "Company",
        Owner::Person(_) => "Mine",
        Owner::Project(_) => "One project",
    }
}

#[component]
pub(crate) fn OwnerBadge(owner: Owner) -> Element {
    match owner {
        Owner::Company => rsx! {},
        _ => rsx! { Badge { text: owner_label(owner), tone: Tone::Neutral } },
    }
}

/// Owner, versions, the original's changes and the file. `dirty`: the page
/// holds changes that are not saved, which taking an update would lose.
#[component]
pub(crate) fn VersionsPod(template: TemplateDto, dirty: bool, action: Action, on_saved: EventHandler<TemplateDto>) -> Element {
    let api = use_api();
    let me = use_principal();
    let mut comparing = use_signal(|| false);
    let mut mentions = use_signal(Vec::<String>::new);
    let mut saved_to = use_signal(|| None::<String>);
    let t = template.clone();
    let id = t.id;
    let can_edit = t.can_edit;
    let mine = Owner::Person(me.person);
    let loaded = use_projects();
    let projects = match &*loaded.read() {
        Some(Ok(list)) => list.clone(),
        _ => Vec::new(),
    };
    let owner_id = match t.owner {
        Owner::Company => "company".to_string(),
        Owner::Project(p) => p.to_string(),
        o if o == mine => "me".to_string(),
        Owner::Person(p) => p.to_string(),
    };
    let mut owners = vec![
        Choice::new("company", "The company"),
        Choice::new("me", "Me: only I see it in the list"),
    ];
    owners.extend(projects.iter().map(|p| Choice::new(p.id.to_string(), format!("Project {} {}", p.code, p.name))));
    if !owners.iter().any(|c| c.id == owner_id) {
        owners.push(Choice::new(&owner_id, "Another person"));
    }
    let behind = t.came_from.clone().filter(|c| c.now > c.version);
    let (a1, a2, a3) = (api.clone(), api.clone(), api.clone());
    rsx! {
        Pod { title: "Owner and versions",
            Fields {
                Field { label: "Belongs to", style: "max-width:260px",
                    EngineerInput { compact: true, disabled: !can_edit || t.starter.is_some() || action.busy(), choice: owner_id, choices: owners,
                        on_choice: move |v: String| {
                            let owner = match v.as_str() {
                                "me" => mine,
                                "company" => Owner::Company,
                                project => match project.parse() {
                                    Ok(p) => Owner::Project(p),
                                    Err(_) => return,
                                },
                            };
                            let api = a1.clone();
                            action.run(async move { on_saved.call(client::set_owner(&api, id, owner).await?); Ok(()) });
                        }
                    }
                }
                Field { label: "Version",
                    p { class: "flow-fact", "{t.version}"
                        if t.used > 0 { span { class: "muted", " · used on {plural(t.used as usize, \"job\", \"jobs\")}" } }
                    }
                }
                if t.owner == Owner::Company && t.version > 1 {
                    Field { label: "Older jobs", style: "max-width:320px",
                        label { class: "inline-check",
                            input { r#type: "checkbox", checked: t.required == t.version, disabled: !can_edit || action.busy(),
                                onchange: { let version = t.version; move |e: FormEvent| {
                                    let to = if e.checked() { version } else { 0 };
                                    let api = a2.clone();
                                    action.run(async move { on_saved.call(client::set_required(&api, id, to).await?); Ok(()) });
                                } } }
                            "Ask jobs on older versions to move to this one"
                        }
                    }
                }
            }
            if let Some(c) = &t.came_from {
                p { class: "muted", "A copy of \"{c.name}\", version {c.version}." }
            }
            Commands {
                if let Some(c) = &behind {
                    if can_edit {
                        Button { small: true, onclick: move |_| comparing.toggle(), "See what changed in the original (version {c.now})" }
                    }
                }
                Button { small: true, busy: action.busy(),
                    onclick: move |_| {
                        let api = a3.clone();
                        action.run(async move {
                            let out: ExportDto = api.get(&client::template_package(id)).await?;
                            mentions.set(out.mentions);
                            let name = format!("{}.workflow.json", out.package.body.name);
                            match serde_json::to_vec_pretty(&out.package)
                                .map_err(|e| e.to_string())
                                .and_then(|b| ses_ui::files::save_and_open("Workflows", &name, &b))
                            {
                                Ok(path) => saved_to.set(Some(path.display().to_string())),
                                Err(e) => action.fail(e),
                            }
                            Ok(())
                        });
                    },
                    "Save as a file to share"
                }
                span { class: "muted", "The file holds the steps only: no people, jobs or times." }
            }
            if let Some(path) = saved_to() { p { class: "muted", "Saved to {path}." } }
            if !mentions().is_empty() {
                Banner { tone: Tone::Warn, message: format!("Before you send that file: its words mention {}. Take them out of the workflow and save it again.", mentions().join(", ")) }
            }
            if comparing() {
                SourceUpdate { template: t.clone(), dirty, action, on_saved: move |t| { comparing.set(false); on_saved.call(t); } }
            }
        }
    }
}

#[component]
fn SourceUpdate(template: TemplateDto, dirty: bool, action: Action, on_saved: EventHandler<TemplateDto>) -> Element {
    let api = use_api();
    let (id, revision) = (template.id, template.revision);
    let update = use_get::<TemplateUpdate>(move || client::template_update(id));
    rsx! {
        {show(update, move |u| {
            let (api, to) = (api.clone(), u.to);
            rsx! {
                Changes { list: u.changes.clone() }
                Commands {
                    Button { primary: true, busy: action.busy(), disabled: dirty,
                        onclick: move |_| {
                            let api = api.clone();
                            action.run(async move {
                                on_saved.call(client::take_template_update(&api, id, revision, to).await?);
                                Ok(())
                            });
                        },
                        "Take these changes"
                    }
                    if dirty { span { class: "muted", "Save or discard your own changes first." } }
                }
            }
        })}
    }
}

/// The workflow as it is on the page, saved or not, held against past jobs.
#[component]
pub(crate) fn PastJobsPod(template: TemplateDto, body: Signal<TemplateBody>, can_edit: bool, action: Action) -> Element {
    let api = use_api();
    let mut body = body;
    let mut jobs = use_signal(|| None::<Vec<ReplayJob>>);
    let mut times = use_signal(|| None::<Vec<Estimate>>);
    let id = template.id;
    let ask = move || TryWorkflow { body: body.peek().clone(), template: Some(id) };
    let (a1, a2) = (api.clone(), api.clone());
    rsx! {
        Pod { title: "What past jobs say",
            note: "Holds this page, with your unsaved changes, against jobs that have work done.".to_string(),
            Commands {
                Button { small: true, busy: action.busy(), onclick: move |_| {
                    let api = a1.clone();
                    action.run(async move { jobs.set(Some(client::replay(&api, &ask()).await?)); Ok(()) });
                }, "Try it on past jobs" }
                Button { small: true, busy: action.busy(), onclick: move |_| {
                    let api = a2.clone();
                    action.run(async move { times.set(Some(client::estimates(&api, &ask()).await?)); Ok(()) });
                }, "Suggest estimates" }
            }
            if let Some(list) = jobs() {
                if list.is_empty() { EmptyState { message: "No past job shares a step with this workflow yet." } }
                else {
                    div { class: "table-scroll", table {
                        thead { tr { th { "Job" } th { class: "num", "Steps matched" } th { "Work it has no step for" } th { "Steps the job never had" } th { "Finished without proof" } th { class: "num", "Estimate / actual" } } }
                        tbody { for j in list.iter() {
                            tr { key: "{j.project.id}",
                                td { span { class: "mono", "{j.project.code}" } " {j.project.name}" if !j.finished { span { class: "muted", " (still open)" } } }
                                td { class: "num", "{j.matched}" }
                                td { "{j.extra.join(\", \")}" }
                                td { "{j.unused.join(\", \")}"
                                    if !j.not_needed.is_empty() { span { class: "muted", " Not needed there: {j.not_needed.join(\", \")}" } }
                                }
                                td { "{j.unproven.join(\", \")}" }
                                td { class: "num nowrap", "{hours_minutes(j.planned_minutes)} / {hours_minutes(j.actual_minutes)}" }
                            }
                        } }
                    } }
                }
            }
            if let Some(list) = times() {
                if list.is_empty() { EmptyState { message: "No finished step like these has time on it yet." } }
                else {
                    div { class: "table-scroll", table {
                        thead { tr { th { "Step" } th { class: "num", "Jobs" } th { class: "num", "Range" } th { class: "num", "Typical" } th { "Latest of this type" } th { class: "num", "Estimate now" } th { "" } } }
                        tbody { for e in list.iter() {
                            {
                                let step = body.read().tasks.iter().find(|t| t.key == e.step).cloned();
                                // Whole hours, rounded up: the plan stores hours.
                                let hours = e.typical.div_ceil(60);
                                let key = e.step.clone();
                                match step {
                                    None => rsx! {},
                                    Some(s) => rsx! {
                                        tr { key: "{e.step}",
                                            td { "{s.name}" }
                                            td { class: "num", "{e.jobs}" }
                                            td { class: "num nowrap", "{hours_minutes(e.low)} – {hours_minutes(e.high)}" }
                                            td { class: "num", "{hours_minutes(e.typical)}" }
                                            td { if let Some((code, m)) = &e.closest { "{code}: {hours_minutes(*m)}" } }
                                            td { class: "num", "{s.hours} h" }
                                            td { class: "right",
                                                if can_edit && hours != s.hours {
                                                    Button { small: true, onclick: move |_| body.with_mut(|b| if let Some(t) = b.tasks.iter_mut().find(|t| t.key == key) { t.hours = hours }), "Use {hours} h" }
                                                }
                                            }
                                        }
                                    },
                                }
                            }
                        } }
                    } }
                }
            }
        }
    }
}

/// Bring in a workflow another company saved as a file.
#[component]
pub(crate) fn ImportPod(action: Action, on_done: EventHandler<()>) -> Element {
    let api = use_api();
    let me = use_principal();
    let nav = navigator();
    let mut picked = use_signal(|| None::<WorkflowPackage>);
    let mut missing = use_signal(|| None::<(String, Vec<String>)>);
    let read = move |files: Vec<dioxus::html::FileData>| async move {
        let Some(file) = files.into_iter().next() else { return };
        let parsed = match file.read_bytes().await {
            Ok(b) => serde_json::from_slice::<WorkflowPackage>(&b).map_err(|_| "That file is not a workflow.".to_string()),
            Err(e) => Err(format!("Could not read the file: {e}")),
        };
        match parsed {
            Ok(p) => picked.set(Some(p)),
            Err(e) => action.fail(e),
        }
    };
    let bring = move |owner: Owner| {
        let api = api.clone();
        let Some(package) = picked.peek().clone() else { return };
        action.run(async move {
            let got = client::import_package(&api, &ImportPackage { package, owner }).await?;
            on_done.call(());
            let page = format!("/planning/templates/{}", got.template.id);
            if got.missing.is_empty() {
                nav.push(page);
            } else {
                missing.set(Some((page, got.missing)));
            }
            Ok(())
        });
    };
    let b2 = bring.clone();
    rsx! {
        Pod { title: "Bring in a workflow file",
            input { r#type: "file", accept: ".json", onchange: move |e| read(e.files()) }
            if let Some((page, list)) = missing() {
                Banner { tone: Tone::Warn, message: format!("Brought in. This installation has nothing for: {}. Those parts wait or are skipped until you change them.", list.join(", ")) }
                Commands { Button { onclick: move |_| { nav.push(page.clone()); }, "Open it" } }
            } else if let Some(p) = picked() {
                p { b { "{p.body.name}" } span { class: "muted", " · {plural(p.body.phases.len(), \"phase\", \"phases\")} · {plural(p.body.tasks.len(), \"step\", \"steps\")}" } }
                Commands {
                    Button { primary: true, busy: action.busy(), onclick: move |_| bring(Owner::Company), "Add for the company" }
                    Button { busy: action.busy(), onclick: move |_| b2(Owner::Person(me.person)), "Add for me" }
                }
            }
        }
    }
}
