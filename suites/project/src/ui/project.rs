use dioxus::prelude::*;
use ses_ui::{
    hours_minutes, reload, show, show_list, stamp, status_badge, use_action, use_api, use_get, Banner, Card,
    PageHeader, PersonName, Tone, TotalLine,
};

use super::members_card::MembersCard;
use super::tasks_card::TasksCard;
use super::BASE;
use crate::dto::*;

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
    let action = use_action();

    let detail = use_get::<ProjectDetail>(move || format!("{BASE}/projects/{}", id()));
    let activity = use_get::<Vec<ActivityDto>>(move || format!("{BASE}/projects/{}/activity", id()));
    let time = use_get::<Vec<TimeEntryDto>>(move || format!("{BASE}/projects/{}/time", id()));

    let refresh_all = move || {
        reload(detail);
        reload(activity);
        reload(time);
    };

    rsx! {
        {action.error()}
        {show(detail, |d| {
            let project = d.project.clone();
            let closed = project.status == ProjectStatus::Closed;
            let can_manage = d.can_manage;
            rsx! {
                PageHeader {
                    title: format!("{} · {}", project.code, project.name),
                    subtitle: format!("Client: {}", project.client_name),
                    {status_badge(project.status)}
                    if can_manage {
                        button { class: "btn", disabled: action.busy(),
                            onclick: {
                                let api = api.clone();
                                let pid = project.id;
                                move |_| {
                                    let api = api.clone();
                                    let status = if closed { ProjectStatus::Active } else { ProjectStatus::Closed };
                                    action.run(async move {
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
                    Banner { tone: Tone::Info, message: "This project is closed. Reopen it to add tasks or log time." }
                }
                div { class: "cols",
                    if part.shows(Part::Tasks) {
                        TasksCard { detail: d.clone(), action, on_change: move |_| refresh_all() }
                    }
                    if part.shows(Part::Team) {
                        MembersCard { detail: d.clone(), action, on_change: move |_| refresh_all() }
                    }
                }
                div { class: "cols",
                    if part.shows(Part::Time) {
                        Card { title: "Time on this project",
                            {show_list(time, "No time logged yet.", |entries| {
                                let total: u32 = entries.iter().map(|e| e.minutes).sum();
                                rsx! {
                                    table {
                                        thead { tr { th { "Date" } th { "Who" } th { "Task" } th { class: "num", "Hours" } th { "Status" } } }
                                        tbody {
                                            for e in entries.iter() {
                                                tr { key: "{e.id}",
                                                    td { "{e.date}" }
                                                    td { PersonName { id: e.person } }
                                                    td { "{e.task_name}" }
                                                    td { class: "num", "{hours_minutes(e.minutes)}" }
                                                    td { {status_badge(e.status)} }
                                                }
                                            }
                                        }
                                    }
                                    TotalLine { text: format!("Total {} h", hours_minutes(total)) }
                                }
                            })}
                        }
                    }
                    if part.shows(Part::Activity) {
                        Card { title: "Activity",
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
        })}
    }
}
