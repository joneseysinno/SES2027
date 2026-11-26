use dioxus::prelude::*;
use ses_ui::{act, hours_minutes, person_name, reload, show, show_error, stamp, use_api, use_directory, Badge, PageHeader};

use super::members_card::MembersCard;
use super::tasks_card::TasksCard;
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
