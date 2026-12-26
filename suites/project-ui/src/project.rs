use dioxus::prelude::*;
use ses_ui::{
    Banner, Button, Commands, Page, PersonName, Pod, Row, Table, Tone, hours_minutes, reload, show,
    show_list, stamp, use_action, use_api, use_get,
};

use super::members_card::MembersCard;
use super::tasks_card::TasksCard;
use crate::status_badge;
use suite_project::client;
use suite_project::dto::*;

/// Which part of a project a page shows. `Summary` shows all of them; the
/// others show the header and one pod, for the project tree's Overview items.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Summary,
    Tasks,
    Team,
    Time,
    Activity,
}

impl Part {
    fn shows(self, pod: Part) -> bool {
        self == Part::Summary || self == pod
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
    let action = use_action();

    let detail = use_get::<ProjectDetail>(move || client::project(id()));
    let activity = use_get::<Vec<ActivityDto>>(move || client::project_activity(id()));
    let time = use_get::<Vec<TimeEntryDto>>(move || client::project_time(id()));

    let refresh_all = move || {
        reload(detail);
        reload(activity);
        reload(time);
    };

    rsx! {
        {show(detail, |d| {
            let project = d.project.clone();
            let closed = project.status == ProjectStatus::Closed;
            let can_manage = d.can_manage;
            rsx! {
                Page {
                    title: format!("{} · {}", project.code, project.name),
                    subtitle: [
                        format!("Client: {}", project.client_name),
                        project.site.category.clone(),
                        project.site.one_line(),
                    ]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
                    status: rsx! { {status_badge(project.status)} },
                    commands: rsx! {
                        if can_manage {
                            Commands {
                                Button { icon: if closed { "history" } else { "archive" }, busy: action.busy(),
                                    onclick: {
                                        let api = api.clone();
                                        let pid = project.id;
                                        move |_| {
                                            let api = api.clone();
                                            let status = if closed { ProjectStatus::Active } else { ProjectStatus::Closed };
                                            action.run(async move {
                                                client::set_project_status(&api, pid, status).await?;
                                                refresh_all();
                                                Ok(())
                                            });
                                        }
                                    },
                                    if closed { "Reopen project" } else { "Close project" }
                                }
                            }
                        }
                    },
                    notices: rsx! {
                        {action.error()}
                        if closed {
                            Banner { tone: Tone::Info, message: "This project is closed. Reopen it to add tasks or log time." }
                        }
                    },
                    if !project.description.is_empty() {
                        Pod {
                            div { class: "muted", "{project.description}" }
                        }
                    }
                    if part.shows(Part::Tasks) || part.shows(Part::Team) {
                        Row {
                            if part.shows(Part::Tasks) {
                                TasksCard { detail: d.clone(), action, on_change: move |_| refresh_all() }
                            }
                            if part.shows(Part::Team) {
                                MembersCard { detail: d.clone(), action, on_change: move |_| refresh_all() }
                            }
                        }
                    }
                    if part.shows(Part::Time) || part.shows(Part::Activity) {
                        Row {
                            if part.shows(Part::Time) {
                                Pod { title: "Time on this project",
                                    {show_list(time, "No time logged yet.", |entries| {
                                        let total: u32 = entries.iter().map(|e| e.minutes).sum();
                                        rsx! {
                                            Table {
                                                total: Some(format!("Total {} h", hours_minutes(total))),
                                                head: rsx! {
                                                    tr { th { "Date" } th { "Who" } th { "Task" } th { class: "num", "Hours" } th { "Status" } }
                                                },
                                                body: rsx! {
                                                    for e in entries.iter() {
                                                        tr { key: "{e.id}",
                                                            td { "{e.date}" }
                                                            td { PersonName { id: e.person } }
                                                            td { "{e.task_name}" }
                                                            td { class: "num", "{hours_minutes(e.minutes)}" }
                                                            td { {status_badge(e.status)} }
                                                        }
                                                    }
                                                },
                                            }
                                        }
                                    })}
                                }
                            }
                            if part.shows(Part::Activity) {
                                Pod { title: "Activity",
                                    {show_list(activity, "Nothing yet.", |items| rsx! {
                                        ul { class: "feed",
                                            for a in items.iter() {
                                                li { key: "{a.id}",
                                                    b { PersonName { id: a.actor } }
                                                    " {a.summary}"
                                                    span { class: "when", "{stamp(a.at)}" }
                                                }
                                            }
                                        }
                                    })}
                                }
                            }
                        }
                    }
                }
            }
        })}
    }
}
