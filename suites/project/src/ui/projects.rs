use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{act, reload, show, show_error, use_api, use_principal, Badge, PageHeader};

use super::project_tone;
use crate::dto::*;

const PROJECT_BASE: &str = "/api/project";

#[component]
pub fn ProjectsPage() -> Element {
    let api = use_api();
    let me = use_principal();
    let nav = navigator();
    let mut show_form = use_signal(|| false);

    let projects = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<ProjectDto>>(&format!("{PROJECT_BASE}/projects")).await }
        })
    };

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
                nav.push(format!("/projects/{id}"));
            } }
        }
        div { class: "card",
            {show(projects, |list| {
                if list.is_empty() {
                    return rsx! { div { class: "empty", "No projects yet." } };
                }
                rsx! {
                    table {
                        thead { tr {
                            th { "Code" } th { "Name" } th { "Client" } th { "Status" }
                        } }
                        tbody {
                            for p in list.iter() {
                                tr { key: "{p.id}", class: "clickable",
                                    onclick: {
                                        let id = p.id;
                                        move |_| { nav.push(format!("/projects/{id}")); }
                                    },
                                    td { class: "mono", "{p.code}" }
                                    td { "{p.name}" }
                                    td { "{p.client_name}" }
                                    td { Badge {
                                        text: if p.status == ProjectStatus::Active { "Active" } else { "Closed" },
                                        tone: project_tone(p.status),
                                    } }
                                }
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
    let error = use_signal(|| None::<String>);
    let mut code = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut client = use_signal(String::new);
    let mut new_client = use_signal(String::new);
    let mut busy = use_signal(|| false);

    let clients = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            async move { api.get::<Vec<ClientDto>>(&format!("{PROJECT_BASE}/clients")).await }
        })
    };

    let submit = move |_| {
        let api = api.clone();
        busy.set(true);
        let (code, name, description) = (code(), name(), description());
        let (picked, typed) = (client(), new_client());
        let done = move |busy_flag: Signal<bool>| {
            let mut busy_flag = busy_flag;
            busy_flag.set(false);
        };
        act(error, async move {
            let result: Result<NodeRef, ses_ui::ApiError> = async {
                let client_id = if !typed.trim().is_empty() {
                    let created: ClientDto = api
                        .post(
                            &format!("{PROJECT_BASE}/clients"),
                            &NewClient { name: typed.trim().to_string(), email: String::new(), notes: String::new() },
                        )
                        .await?;
                    created.id
                } else {
                    picked.parse::<NodeRef>().map_err(|_| ses_ui::ApiError {
                        status: 0,
                        message: "Pick a client or type a new client's name.".into(),
                    })?
                };
                let project: ProjectDto = api
                    .post(
                        &format!("{PROJECT_BASE}/projects"),
                        &NewProject { code, name, description, client: client_id },
                    )
                    .await?;
                Ok(project.id)
            }
            .await;
            done(busy);
            match result {
                Ok(id) => {
                    on_created.call(id);
                    Ok(())
                }
                Err(e) => Err(e),
            }
        });
    };

    rsx! {
        div { class: "card",
            h2 { "New project" }
            {show_error(error)}
            div { class: "form-row",
                label { class: "field", span { "Project code" }
                    input { value: "{code}", placeholder: "2027-014", oninput: move |e| code.set(e.value()) } }
                label { class: "field", span { "Name" }
                    input { value: "{name}", placeholder: "Crane pad, Plant 3", oninput: move |e| name.set(e.value()) } }
            }
            label { class: "field", span { "Description" }
                textarea { value: "{description}", oninput: move |e| description.set(e.value()) } }
            div { class: "form-row",
                label { class: "field", span { "Client" }
                    select { value: "{client}", onchange: move |e| client.set(e.value()),
                        option { value: "", "Select a client…" }
                        if let Some(Ok(list)) = &*clients.read() {
                            for c in list.iter() {
                                option { key: "{c.id}", value: "{c.id}", "{c.name}" }
                            }
                        }
                    } }
                label { class: "field", span { "…or a new client" }
                    input { value: "{new_client}", placeholder: "Client name", oninput: move |e| new_client.set(e.value()) } }
            }
            button { class: "btn primary", disabled: busy(), onclick: submit, "Create project" }
        }
    }
}
