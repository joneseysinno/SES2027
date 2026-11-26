use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{use_api, use_directory, Action, Badge, Card, Checkbox, PersonName, Tone};

use super::BASE;
use crate::dto::*;

#[component]
pub(super) fn MembersCard(detail: ProjectDetail, action: Action, on_change: EventHandler<()>) -> Element {
    let api = use_api();
    let directory = use_directory();
    let mut pick = use_signal(String::new);
    let as_manager = use_signal(|| false);
    let project = detail.project.id;
    let can_manage = detail.can_manage;
    let member_ids: Vec<NodeRef> = detail.members.iter().map(|m| m.person).collect();

    let add = {
        let api = api.clone();
        move |_| {
            let api = api.clone();
            let Ok(person) = pick().parse::<NodeRef>() else {
                return action.fail("Choose a person to add.");
            };
            let manager = as_manager();
            action.run(async move {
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
        Card { title: "Team",
            table {
                tbody {
                    for m in detail.members.iter() {
                        {
                            let person = m.person;
                            let api = api.clone();
                            rsx! {
                                tr { key: "{m.person}",
                                    td { PersonName { id: m.person } }
                                    td { if m.manager { Badge { text: "Manager", tone: Tone::Info } } }
                                    td { class: "right",
                                        if can_manage {
                                            button { class: "btn small danger", disabled: action.busy(),
                                                onclick: move |_| {
                                                    let api = api.clone();
                                                    action.run(async move {
                                                        api.delete(&format!("{BASE}/projects/{project}/members/{person}")).await?;
                                                        on_change.call(());
                                                        Ok(())
                                                    });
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
                div { class: "actions",
                    select { value: "{pick}", onchange: move |e| pick.set(e.value()),
                        option { value: "", "Add a person…" }
                        if let Some(Ok(people)) = &*directory.read() {
                            for p in people.iter().filter(|p| p.active && !member_ids.contains(&p.id)) {
                                option { key: "{p.id}", value: "{p.id}", "{p.name}" }
                            }
                        }
                    }
                    Checkbox { label: "Manager", checked: as_manager }
                    button { class: "btn", disabled: action.busy(), onclick: add, "Add" }
                }
            }
        }
    }
}
