use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{
    project_path, reload, show_list, status_badge, use_action, use_api, use_get, use_principal, ApiError, Card,
    ClickableRow, Field, PageHeader, TextArea, TextInput,
};

use super::BASE;
use crate::dto::*;

#[component]
pub fn ProjectsPage() -> Element {
    let me = use_principal();
    let nav = navigator();
    let mut show_form = use_signal(|| false);
    let projects = use_get::<Vec<ProjectDto>>(|| format!("{BASE}/projects"));

    rsx! {
        PageHeader { title: "Projects", subtitle: "Everything you can see, newest work first",
            if me.can_create_projects() {
                button { class: "btn primary", onclick: move |_| show_form.toggle(),
                    if show_form() { "Cancel" } else { "New project" }
                }
            }
        }
        if show_form() {
            NewProjectForm { on_created: move |id: NodeRef| {
                show_form.set(false);
                reload(projects);
                nav.push(project_path(&id.to_string(), ""));
            } }
        }
        div { class: "card",
            {show_list(projects, "No projects yet.", |list| rsx! {
                table {
                    thead { tr {
                        th { "Code" } th { "Name" } th { "Client" } th { "Status" }
                    } }
                    tbody {
                        for p in list.iter() {
                            ClickableRow { key: "{p.id}", to: project_path(&p.id.to_string(), ""),
                                td { class: "mono", "{p.code}" }
                                td { "{p.name}" }
                                td { "{p.client_name}" }
                                td { {status_badge(p.status)} }
                            }
                        }
                    }
                }
            })}
        }
    }
}

#[component]
fn NewProjectForm(on_created: EventHandler<NodeRef>) -> Element {
    let api = use_api();
    let action = use_action();
    let code = use_signal(String::new);
    let name = use_signal(String::new);
    let description = use_signal(String::new);
    let mut client = use_signal(String::new);
    let new_client = use_signal(String::new);
    let clients = use_get::<Vec<ClientDto>>(|| format!("{BASE}/clients"));

    let submit = move |_| {
        let api = api.clone();
        let (code, name, description) = (code(), name(), description());
        let (picked, typed) = (client(), new_client());
        if typed.trim().is_empty() && picked.parse::<NodeRef>().is_err() {
            return action.fail("Pick a client or type a new client's name.");
        }
        action.run(async move {
            let client_id = if !typed.trim().is_empty() {
                let created: ClientDto = api
                    .post(
                        &format!("{BASE}/clients"),
                        &NewClient { name: typed.trim().to_string(), email: String::new(), notes: String::new() },
                    )
                    .await?;
                created.id
            } else {
                picked.parse::<NodeRef>().map_err(|_| ApiError { status: 0, message: "Pick a client.".into() })?
            };
            let project: ProjectDto = api
                .post(&format!("{BASE}/projects"), &NewProject { code, name, description, client: client_id })
                .await?;
            on_created.call(project.id);
            Ok(())
        });
    };

    rsx! {
        Card { title: "New project",
            {action.error()}
            div { class: "form-row",
                TextInput { label: "Project code", value: code, placeholder: "2027-014" }
                TextInput { label: "Name", value: name, placeholder: "Crane pad, Plant 3" }
            }
            TextArea { label: "Description", value: description }
            div { class: "form-row",
                Field { label: "Client",
                    select { value: "{client}", onchange: move |e| client.set(e.value()),
                        option { value: "", "Select a client…" }
                        if let Some(Ok(list)) = &*clients.read() {
                            for c in list.iter() {
                                option { key: "{c.id}", value: "{c.id}", "{c.name}" }
                            }
                        }
                    }
                }
                TextInput { label: "…or a new client", value: new_client, placeholder: "Client name" }
            }
            button { class: "btn primary", disabled: action.busy(), onclick: submit, "Create project" }
        }
    }
}
