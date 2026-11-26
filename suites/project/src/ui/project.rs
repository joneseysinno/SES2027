use dioxus::prelude::*;
use ses_ports::auth::PersonDto;
use ses_ports::NodeRef;
use ses_ui::{act, hours_minutes, person_name, reload, show, show_error, stamp, use_api, use_directory, Badge, PageHeader};

use super::{project_tone, status_tone};
use crate::dto::*;

const BASE: &str = "/api/project";

/// Which part of a project a page shows. `Summary` shows all of them; the
/// others show the header and one card, for the project tree's Overview items.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Summary,
    Tasks,
    Team,
    Time,
    Activity,
}

impl Part {
    fn shows(self, card: Part) -> bool {
        self == Part::Summary || self == card
    }
}

#[component]
pub fn ProjectPage(id: ReadSignal<String>) -> Element {
    rsx! { ProjectView { id, part: Part::Summary } }
}

#[component]
pub fn ProjectTasksPage(id: ReadSignal<String>) -> Element {
    rsx! { ProjectView { id, part: Part::Tasks } }
}

#[component]
pub fn ProjectTeamPage(id: ReadSignal<String>) -> Element {
    rsx! { ProjectView { id, part: Part::Team } }
}

#[component]
pub fn ProjectTimePage(id: ReadSignal<String>) -> Element {
    rsx! { ProjectView { id, part: Part::Time } }
}

#[component]
pub fn ProjectActivityPage(id: ReadSignal<String>) -> Element {
    rsx! { ProjectView { id, part: Part::Activity } }
}

#[component]
fn ProjectView(id: ReadSignal<String>, part: Part) -> Element {
    let api = use_api();
    let directory = use_directory();
    let error = use_signal(|| None::<String>);

    let detail = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let id = id();
            async move { api.get::<ProjectDetail>(&format!("{BASE}/projects/{id}")).await }
        })
    };
    let activity = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let id = id();
            async move { api.get::<Vec<ActivityDto>>(&format!("{BASE}/projects/{id}/activity")).await }
        })
    };
    let time = {
        let api = api.clone();
        use_resource(move || {
            let api = api.clone();
            let id = id();
            async move { api.get::<Vec<TimeEntryDto>>(&format!("{BASE}/projects/{id}/time")).await }
        })
    };

    let refresh_all = move || {
        reload(detail);
        reload(activity);
        reload(time);
    };

    rsx! {
        {show_error(error)}
        {show(detail, |d| {
            let project = d.project.clone();
            let closed = project.status == ProjectStatus::Closed;
            let can_manage = d.can_manage;
            rsx! {
                PageHeader {
                    title: format!("{} · {}", project.code, project.name),
                    subtitle: format!("Client: {}", project.client_name),
                    Badge {
                        text: if closed { "Closed" } else { "Active" },
                        tone: project_tone(project.status),
                    }
                    if can_manage {
                        button { class: "btn",
                            onclick: {
                                let api = api.clone();
                                let pid = project.id;
                                move |_| {
                                    let api = api.clone();
                                    let status = if closed { ProjectStatus::Active } else { ProjectStatus::Closed };
                                    act(error, async move {
                                        let _: ProjectDto = api
                                            .post(&format!("{BASE}/projects/{pid}/status"), &SetProjectStatus { status })
                                            .await?;
                                        refresh_all();
                                        Ok(())
                                    });
                                }
                            },
                            if closed { "Reopen project" } else { "Close project" }
                        }
                    }
                }
                if !project.description.is_empty() {
                    div { class: "card muted", "{project.description}" }
                }
                if closed {
                    div { class: "banner info", "This project is closed. Reopen it to add tasks or log time." }
                }
                div { class: "cols",
                    if part.shows(Part::Tasks) {
                        TasksCard { detail: d.clone(), directory, error, on_change: move |_| refresh_all() }
                    }
                    if part.shows(Part::Team) {
                        MembersCard { detail: d.clone(), directory, error, on_change: move |_| refresh_all() }
                    }
                }
                div { class: "cols",
                    if part.shows(Part::Time) {
                    div { class: "card",
                        h2 { "Time on this project" }
                        {show(time, |entries| {
                            if entries.is_empty() {
                                return rsx! { div { class: "empty", "No time logged yet." } };
                            }
                            let total: u32 = entries.iter().map(|e| e.minutes).sum();
                            rsx! {
                                table {
                                    thead { tr { th { "Date" } th { "Who" } th { "Task" } th { class: "num", "Hours" } th { "Status" } } }
                                    tbody {
                                        for e in entries.iter() {
                                            tr { key: "{e.id}",
                                                td { "{e.date}" }
                                                td { "{person_name(&directory, &e.person)}" }
                                                td { "{e.task_name}" }
                                                td { class: "num", "{hours_minutes(e.minutes)}" }
                                                td { Badge { text: e.status.label(), tone: status_tone(e.status) } }
                                            }
                                        }
                                    }
                                }
                                div { class: "muted right", "Total {hours_minutes(total)} h" }
                            }
                        })}
                    }
                    }
                    if part.shows(Part::Activity) {
                    div { class: "card",
                        h2 { "Activity" }
                        {show(activity, |items| {
                            if items.is_empty() {
                                return rsx! { div { class: "empty", "Nothing yet." } };
                            }
                            rsx! {
                                ul { class: "feed",
                                    for a in items.iter() {
                                        li { key: "{a.id}",
                                            b { "{person_name(&directory, &a.actor)}" }
                                            " {a.summary}"
                                            span { class: "when", "{stamp(a.at)}" }
                                        }
                                    }
                                }
                            }
                        })}
                    }
                    }
                }
            }
        })}
    }
}

type Directory = Resource<Result<Vec<PersonDto>, ses_ui::ApiError>>;

#[component]
fn TasksCard(detail: ProjectDetail, directory: Directory, error: Signal<Option<String>>, on_change: EventHandler<()>) -> Element {
    let api = use_api();
    let mut name = use_signal(String::new);
    let closed = detail.project.status == ProjectStatus::Closed;
    let project = detail.project.id;
    let member_ids: Vec<NodeRef> = detail.members.iter().map(|m| m.person).collect();

    let add = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let task_name = name();
            act(error, async move {
                let _: TaskDto = api
                    .post(
                        &format!("{BASE}/projects/{project}/tasks"),
                        &NewTask { name: task_name, description: String::new(), assignee: None },
                    )
                    .await?;
                name.set(String::new());
                on_change.call(());
                Ok(())
            });
        }
    };

    rsx! {
        div { class: "card",
            h2 { "Tasks" }
            if detail.tasks.is_empty() {
                div { class: "empty", "No tasks yet." }
            }
            table {
                tbody {
                    for t in detail.tasks.iter() {
                        {
                            let done = t.status == TaskStatus::Done;
                            let tid = t.id;
                            let assigned = t.assignee.map(|a| a.to_string()).unwrap_or_default();
                            rsx! {
                                tr { key: "{t.id}",
                                    td { style: "width:28px",
                                        input { r#type: "checkbox", checked: done, disabled: !detail.can_work,
                                            onchange: {
                                                let api = api.clone();
                                                move |e: FormEvent| {
                                                    let api = api.clone();
                                                    let status = if e.checked() { TaskStatus::Done } else { TaskStatus::Open };
                                                    act(error, async move {
                                                        let _: TaskDto = api
                                                            .post(&format!("{BASE}/tasks/{tid}/status"), &SetTaskStatus { status })
                                                            .await?;
                                                        on_change.call(());
                                                        Ok(())
                                                    });
                                                }
                                            } }
                                    }
                                    td { class: if done { "muted" } else { "" },
                                        if done { s { "{t.name}" } } else { "{t.name}" }
                                    }
                                    td { style: "width:170px",
                                        select { value: "{assigned}", disabled: !detail.can_work,
                                            onchange: {
                                                let api = api.clone();
                                                move |e: FormEvent| {
                                                    let api = api.clone();
                                                    let assignee = e.value().parse::<NodeRef>().ok();
                                                    act(error, async move {
                                                        let _: TaskDto = api
                                                            .post(&format!("{BASE}/tasks/{tid}/assign"), &AssignTask { assignee })
                                                            .await?;
                                                        on_change.call(());
                                                        Ok(())
                                                    });
                                                }
                                            },
                                            option { value: "", "Unassigned" }
                                            for m in member_ids.iter() {
                                                option { key: "{m}", value: "{m}", "{person_name(&directory, m)}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if detail.can_work && !closed {
                div { class: "actions", style: "margin-top:10px",
                    input { value: "{name}", placeholder: "New task name", oninput: move |e| name.set(e.value()) }
                    button { class: "btn", onclick: add, "Add" }
                }
            }
        }
    }
}

#[component]
fn MembersCard(detail: ProjectDetail, directory: Directory, error: Signal<Option<String>>, on_change: EventHandler<()>) -> Element {
    let api = use_api();
    let mut pick = use_signal(String::new);
    let mut as_manager = use_signal(|| false);
    let project = detail.project.id;
    let can_manage = detail.can_manage;
    let member_ids: Vec<NodeRef> = detail.members.iter().map(|m| m.person).collect();

    let add = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let Ok(person) = pick().parse::<NodeRef>() else {
                return;
            };
            let manager = as_manager();
            act(error, async move {
                let _: Vec<MemberDto> = api
                    .post(&format!("{BASE}/projects/{project}/members"), &NewMember { person, manager })
                    .await?;
                pick.set(String::new());
                on_change.call(());
                Ok(())
            });
        }
    };

    rsx! {
        div { class: "card",
            h2 { "Team" }
            table {
                tbody {
                    for m in detail.members.iter() {
                        {
                            let person = m.person;
                            rsx! {
                                tr { key: "{m.person}",
                                    td { "{person_name(&directory, &m.person)}" }
                                    td { if m.manager { Badge { text: "Manager", tone: "info" } } }
                                    td { class: "right",
                                        if can_manage {
                                            button { class: "btn small danger",
                                                onclick: {
                                                    let api = api.clone();
                                                    move |_| {
                                                        let api = api.clone();
                                                        act(error, async move {
                                                            api.delete(&format!("{BASE}/projects/{project}/members/{person}")).await?;
                                                            on_change.call(());
                                                            Ok(())
                                                        });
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
            if can_manage {
                div { class: "actions", style: "margin-top:10px",
                    select { value: "{pick}", onchange: move |e| pick.set(e.value()),
                        option { value: "", "Add a person…" }
                        if let Some(Ok(people)) = &*directory.read() {
                            for p in people.iter().filter(|p| p.active && !member_ids.contains(&p.id)) {
                                option { key: "{p.id}", value: "{p.id}", "{p.name}" }
                            }
                        }
                    }
                    label { class: "inline-check", style: "margin:0",
                        input { r#type: "checkbox", checked: as_manager(), onchange: move |e| as_manager.set(e.checked()) }
                        "Manager"
                    }
                    button { class: "btn", onclick: add, "Add" }
                }
            }
        }
    }
}
