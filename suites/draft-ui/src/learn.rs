//! The learner beside the scan review (ADR 0059).
//!
//! Which office a set came from (picked, made, or proposed from how the
//! set looks), how much has been learnt, which finds to check first (the
//! least sure), and, on each find, the learner's second opinion when it has
//! one. Nothing here changes a find: a person still ticks or picks.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Button, EngineerInput, use_action, use_api, use_get};
use suite_draft::client;
use suite_draft::learn::{EditProfile, LearnedDto, LearnedFind, NONE, ProfileDto, SetProfile};

pub(crate) const CSS: &str = r#"
.sc-learn { border: 1px solid var(--line, #d0d5dc); border-radius: 6px; padding: 6px 8px; margin: 6px 0 8px; font-size: 12px; display: grid; gap: 6px; }
.sc-learn-row { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
.sc-learn select { font-size: 12px; }
.sc-learn .chip { border: 1px solid var(--line, #d0d5dc); border-radius: 10px; padding: 1px 8px; background: var(--panel); color: var(--text); cursor: pointer; font-size: 12px; }
.sc-learn .chip:hover { background: var(--info-tint, #e8f1fb); }
.sc-learnt { grid-column: 2 / -1; font-size: 12px; }
.sc-learnt.differs { color: var(--warn, #9a5b00); }
.sc-learnt.same { color: var(--muted, #667); }
"#;

/// The learner's label in words.
pub(crate) fn label_words(label: &str) -> String {
    if label == NONE {
        "not there (reject)".into()
    } else {
        label.to_string()
    }
}

/// Office, lessons and what to check first. Asks again after every save
/// of the review (a new `revision`).
#[component]
pub(crate) fn LearnPanel(
    id: NodeRef,
    revision: u64,
    can_edit: bool,
    learned: Signal<Option<LearnedDto>>,
    on_pick: EventHandler<NodeRef>,
) -> Element {
    let mut tick = use_signal(|| 0u32);
    let mut rev = use_signal(|| revision);
    if *rev.peek() != revision {
        rev.set(revision);
    }
    let data = use_get::<LearnedDto>(move || {
        let _ = (tick(), rev());
        client::scan_learned(id)
    });
    let profiles = use_get::<Vec<ProfileDto>>(move || {
        let _ = tick();
        client::read_profiles()
    });
    let mut learned = learned;
    use_effect(move || {
        if let Some(Ok(d)) = &*data.read() {
            learned.set(Some(d.clone()));
        }
    });
    let api = use_api();
    let action = use_action();
    let mut naming = use_signal(|| false);
    let mut new_name = use_signal(String::new);

    let Some(Ok(d)) = data.read().clone() else {
        return rsx! {};
    };
    let list: Vec<ProfileDto> = match &*profiles.read() {
        Some(Ok(v)) => v.clone(),
        _ => Vec::new(),
    };
    let api2 = api.clone();
    let link = move |body: SetProfile| {
        let api = api2.clone();
        action.run(async move {
            client::set_scan_profile(&api, id, &body).await?;
            naming.set(false);
            new_name.set(String::new());
            tick += 1;
            Ok(())
        });
    };
    let link2 = link.clone();
    let link3 = link.clone();
    let mine = d
        .profile
        .and_then(|p| list.iter().find(|x| x.id == p))
        .cloned();
    let api3 = api.clone();
    let set_ours = move |(pid, on): (NodeRef, bool)| {
        let api = api3.clone();
        action.run(async move {
            client::edit_profile(
                &api,
                pid,
                &EditProfile {
                    name: None,
                    ours: Some(on),
                },
            )
            .await?;
            tick += 1;
            Ok(())
        });
    };
    let hint = d
        .likely
        .first()
        .filter(|(p, _, l)| Some(*p) != d.profile && *l >= 0.4)
        .cloned();
    let first: Vec<LearnedFind> = d
        .order
        .iter()
        .filter_map(|f| d.find(*f))
        .filter(|f| f.doubt >= 0.3)
        .take(8)
        .cloned()
        .collect();

    rsx! {
        div { class: "sc-learn",
            div { class: "sc-learn-row",
                b { "Office" }
                select { disabled: !can_edit,
                    onchange: move |e: FormEvent| {
                        let v = e.value();
                        if v == "+" {
                            naming.set(true);
                        } else {
                            link(SetProfile { profile: v.parse().ok(), new_name: None });
                        }
                    },
                    option { value: "", selected: d.profile.is_none(), "Not set" }
                    for p in list.clone() {
                        option { key: "{p.id}", value: "{p.id}", selected: Some(p.id) == d.profile, "{p.name}" }
                    }
                    option { value: "+", "New office..." }
                }
                if naming() {
                    EngineerInput { compact: true, placeholder: "Office name".to_string(), text: new_name(), on_text: move |t: String| new_name.set(t) }
                    Button { small: true, onclick: move |_| link2(SetProfile { profile: None, new_name: Some(new_name.peek().clone()) }), "Add" }
                }
                if let Some((p, name, l)) = hint {
                    span { class: "muted", "Looks like {name}'s drawings ({(l * 100.0).round()}% alike)." }
                    if can_edit {
                        Button { small: true, onclick: move |_| link3(SetProfile { profile: Some(p), new_name: None }), "Link to {name}" }
                    }
                }
                if let Some(m) = mine.clone() {
                    label { title: "Structural sheets are drawn in this office's text heights and pens",
                        input { r#type: "checkbox", disabled: !can_edit, checked: m.ours,
                            onchange: move |e: FormEvent| set_ours((m.id, e.checked())) }
                        " Our own office (draw sheets in its style)"
                    }
                }
            }
            div { class: "sc-learn-row muted",
                if d.lessons == 0 {
                    "Nothing learnt yet: every find you tick, retype or reject teaches the reader for next time."
                } else {
                    "Learnt from {d.lessons} checked finds"
                    if d.profile.is_some() { ", {d.profile_lessons} of them from this office" }
                    "."
                }
                if let Some(w) = d.writes_as.clone() { " Structural sheets are drawn in {w}'s style." }
            }
            if !first.is_empty() {
                div { class: "sc-learn-row",
                    span { class: "muted", "Check these first (least sure):" }
                    for f in first {
                        button { key: "{f.id}", class: "chip", title: f.reasons.join(" "),
                            onclick: move |_| on_pick.call(f.id),
                            "{f.key}: {label_words(&f.label)} {(f.sure * 100.0).round()}%"
                        }
                    }
                }
            }
            {action.error()}
        }
    }
}

/// The learner's view of one find, under the reader's reasons: shown when
/// it disagrees, or when it agrees because of a past case.
#[component]
pub(crate) fn LearnLine(find: LearnedFind) -> Element {
    let sure = (find.sure * 100.0).round();
    if !find.agrees {
        let why = find
            .reasons
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        return rsx! { div { class: "sc-learnt differs", "Learnt: {label_words(&find.label)}? ({sure}%) {why}" } };
    }
    match find.reasons.iter().find(|r| r.starts_with("Like ")) {
        Some(r) => rsx! { div { class: "sc-learnt same", "Learnt: agrees ({sure}%). {r}" } },
        None => rsx! {},
    }
}
