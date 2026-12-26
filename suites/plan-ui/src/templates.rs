//! The template library: the office's playbook of reusable job layouts.

use dioxus::prelude::*;
use ses_ui::{
    Badge, Button, Commands, EmptyState, Page, Pod, Tone, reload, show, use_action, use_api,
    use_get, use_principal,
};
use suite_plan::client;
use suite_plan::dto::{Owner, TemplateBody, TemplateDto};
use suite_plan::schedule::template_span;

use crate::widgets::{DeptPill, plural};

#[component]
pub fn TemplatesPage() -> Element {
    let me = use_principal();
    let api = use_api();
    let action = use_action();
    let nav = navigator();
    let mut archived = use_signal(|| false);
    let mut importing = use_signal(|| false);
    let templates = use_get::<Vec<TemplateDto>>(move || client::templates(archived()));

    let new_blank = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            action.run(async move {
                let body = TemplateBody {
                    name: "New template".into(),
                    ..Default::default()
                };
                let made = client::create_template(&api, &body).await?;
                nav.push(format!("/planning/templates/{}", made.id));
                Ok(())
            });
        }
    };

    rsx! {
        Page {
            title: "Templates",
            subtitle: "Reusable job layouts: phases, tasks by department, timing and checklists".to_string(),
            status: rsx! {
                label { class: "inline-check",
                    input { r#type: "checkbox", checked: archived(), onchange: move |e| archived.set(e.checked()) }
                    "Show archived"
                }
            },
            commands: rsx! {
                Commands {
                    if me.can_create_projects() {
                        Button { icon: "plus", busy: action.busy(), onclick: new_blank, "New blank template" }
                        Button { icon: "import", onclick: move |_| importing.toggle(), "Bring in a file" }
                    }
                }
            },
            notices: rsx! { {action.error()} },
            if importing() { crate::workflow::ImportPod { action, on_done: move |_| reload(templates) } }
            {show(templates, |list| {
                if list.is_empty() {
                    return rsx! { Pod { EmptyState { message: "No templates yet." } } };
                }
                rsx! {
                    div { class: "template-grid",
                        for t in list.iter() {
                            TemplateCard { key: "{t.id}", template: t.clone(), on_change: move |_| reload(templates) }
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn TemplateCard(template: TemplateDto, on_change: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let me = use_principal();
    let nav = navigator();
    let t = template.clone();
    let id = t.id;
    let span = template_span(&t.body);
    let hours: u32 = t.body.tasks.iter().map(|x| x.hours).sum();
    let by_dept = t.body.hours_by_department();
    let edit_path = format!("/planning/templates/{id}");

    let duplicate = {
        let api = api.clone();
        move |owner: Owner| {
            let api = api.clone();
            action.run(async move {
                let copy = client::duplicate_template(&api, id, None, owner).await?;
                nav.push(format!("/planning/templates/{}", copy.id));
                Ok(())
            });
        }
    };
    let toggle_archive = {
        let api = api.clone();
        let archived = t.archived;
        move |_| {
            let api = api.clone();
            action.run(async move {
                client::archive_template(&api, id, !archived).await?;
                on_change.call(());
                Ok(())
            });
        }
    };

    rsx! {
        div { class: if t.archived { "template-card archived" } else { "template-card" },
            div { class: "template-card-head",
                h2 { "{t.body.name}" }
                div { class: "chips",
                    crate::workflow::OwnerBadge { owner: t.owner }
                    if t.came_from.as_ref().is_some_and(|c| c.now > c.version) { Badge { text: "Original changed", tone: Tone::Info } }
                    if t.starter.is_some() { Badge { text: "Starter", tone: Tone::Info } }
                    if t.archived { Badge { text: "Archived", tone: Tone::Warn } }
                    if !t.body.category.is_empty() { Badge { text: t.body.category.clone() } }
                }
            }
            if !t.body.description.is_empty() {
                p { class: "muted template-blurb", "{t.body.description}" }
            }
            div { class: "template-facts",
                span { "{plural(t.body.phases.len(), \"phase\", \"phases\")}" }
                span { "{plural(t.body.tasks.len(), \"task\", \"tasks\")}" }
                span { "about {span} working days" }
                if hours > 0 { span { "{hours} h estimated" } }
                if t.used > 0 { span { "used on {plural(t.used as usize, \"job\", \"jobs\")}" } }
            }
            div { class: "template-depts",
                for (d, h) in by_dept.iter() {
                    span { key: "{d}", class: "template-dept",
                        DeptPill { name: d.clone() }
                        if *h > 0 { span { class: "muted", " {h} h" } }
                    }
                }
            }
            {action.error()}
            Commands {
                if me.can_create_projects() && !t.archived {
                    Button { primary: true, small: true,
                        onclick: move |_| { nav.push(format!("/planning/new/{id}")); },
                        "Start a project"
                    }
                }
                Button { small: true, onclick: move |_| { nav.push(edit_path.clone()); },
                    if t.can_edit { "Edit" } else { "View" }
                }
                if t.can_edit {
                    Button { small: true, busy: action.busy(), onclick: { let d = duplicate.clone(); move |_| d(Owner::Company) }, "Duplicate" }
                    Button { small: true, busy: action.busy(),
                        onclick: move |_| duplicate(Owner::Person(me.person)), "Copy for me" }
                    Button { small: true, busy: action.busy(), onclick: toggle_archive,
                        if t.archived { "Restore" } else { "Archive" }
                    }
                }
            }
        }
    }
}
