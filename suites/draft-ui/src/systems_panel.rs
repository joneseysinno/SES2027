//! The systems the picked thing is in (ADR 0144): a wall is an assembly,
//! and it is in the bearing system, the lateral one, or both. Each chip is
//! one link, on or off. The same answer can be given to every other thing
//! made from the same design in one step.

use dioxus::prelude::*;
use ses_ports::{NodeRef, SystemFunction};
use ses_ui::{use_action, use_api};
use suite_draft::client;
use suite_draft::dto::{DrawnThingDto, SetSystemRequest};

/// "Bearing, Lateral", or nothing for a thing in no system.
pub fn words(systems: &[SystemFunction]) -> String {
    systems.iter().map(|f| f.word()).collect::<Vec<_>>().join(", ")
}

/// What bears on a thing that is not in the bearing system yet: a reason
/// to put it there. Never done for the engineer.
pub fn looks_bearing(t: &DrawnThingDto) -> Option<String> {
    if t.systems.contains(&SystemFunction::Bearing) {
        return None;
    }
    let on: Vec<&str> = t.links.iter().filter(|l| !l.own && l.meaning == "rel.bears_on").map(|l| l.to_name.as_str()).collect();
    match on.as_slice() {
        [] => None,
        [one] => Some(format!("{one} bears on it, so it may be bearing.")),
        [first, rest @ ..] => Some(format!("{first} and {} more bear on it, so it may be bearing.", rest.len())),
    }
}

/// The other things made from the same design whose systems differ.
fn others(t: &DrawnThingDto, all: &[DrawnThingDto]) -> Vec<DrawnThingDto> {
    all.iter().filter(|o| o.id != t.id && o.proto.is_some() && o.proto == t.proto && o.systems != t.systems).cloned().collect()
}

/// The requests that give `others` the systems of `t`, one per system
/// something has to change for.
fn same_as(t: &DrawnThingDto, others: &[DrawnThingDto]) -> Vec<(SystemFunction, bool, Vec<String>)> {
    SystemFunction::ALL
        .into_iter()
        .filter_map(|f| {
            let on = t.systems.contains(&f);
            let ids: Vec<String> = others.iter().filter(|o| o.systems.contains(&f) != on).map(|o| o.id.clone()).collect();
            (!ids.is_empty()).then_some((f, on, ids))
        })
        .collect()
}

#[component]
pub fn SystemsPanel(project: String, thing: DrawnThingDto, things: Vec<DrawnThingDto>, revision: u64, on_changed: EventHandler<()>) -> Element {
    let api = use_api();
    let action = use_action();
    let mut said = use_signal(Vec::<String>::new);
    let send = move |sets: Vec<(SystemFunction, bool, Vec<String>)>| {
        let Ok(pid) = project.parse::<NodeRef>() else { return };
        let api = api.clone();
        action.run(async move {
            let mut revision = revision;
            for (function, on, things) in sets {
                let d = client::set_system(&api, pid, &SetSystemRequest { revision, things, function, on }).await?;
                revision = d.revision;
                said.set(d.notes);
            }
            on_changed.call(());
            Ok(())
        });
    };
    let rest = others(&thing, &things);
    let n = rest.len();
    let all = same_as(&thing, &rest);
    rsx! {
        div { class: "dw3-part",
            div { class: "dw3-head",
                strong { "Systems" }
                span { class: "dw3-note", if thing.systems.is_empty() { "in none yet" } else { "what it is for" } }
            }
            div { class: "dw3-pick",
                for f in SystemFunction::ALL {
                    {
                        let on = thing.systems.contains(&f);
                        let send = send.clone();
                        let id = thing.id.clone();
                        rsx! {
                            button { key: "{f.id()}", class: if on { "dw-chip on" } else { "dw-chip" },
                                title: "{f.about()}. A wall can be in both.",
                                "aria-pressed": if on { "true" } else { "false" },
                                disabled: action.busy(),
                                onclick: move |_| send(vec![(f, !on, vec![id.clone()])]),
                                if on { "✓ {f.word()}" } else { "{f.word()}" }
                            }
                        }
                    }
                }
            }
            if let Some(why) = looks_bearing(&thing) {
                div { class: "dw3-note", "{why}" }
            }
            if n > 0 {
                button { class: "dw-chip",
                    title: "Put every other one made from the same design in the same systems as this one",
                    disabled: action.busy(),
                    onclick: move |_| send(all.clone()),
                    if n == 1 { "Same for the other one of these" } else { "Same for the other {n} of these" }
                }
            }
            for (k, n) in said().iter().enumerate() {
                div { key: "n{k}", class: "dw3-note", "{n}" }
            }
            {action.error()}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use suite_draft::dto::LinkDto;

    fn wall(id: &str, systems: &[SystemFunction]) -> DrawnThingDto {
        DrawnThingDto {
            corners: None,
            check: None,
            verified: None,
            id: id.into(),
            name: id.into(),
            kind: "wall".into(),
            proto: Some("wall/wood-2x6-16".into()),
            on: None,
            members: 0,
            flags: vec![],
            handles: vec![],
            proposed: None,
            proposed_from: None,
            links: vec![],
            systems: systems.to_vec(),
            can_join: true,
        }
    }

    #[test]
    fn the_others_are_given_only_what_differs() {
        use SystemFunction::*;
        let a = wall("a", &[Lateral]);
        let all = vec![a.clone(), wall("b", &[Lateral]), wall("c", &[]), wall("d", &[Bearing, Lateral])];
        let rest = others(&a, &all);
        assert_eq!(rest.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["c", "d"]);
        assert_eq!(same_as(&a, &rest), vec![(Bearing, false, vec!["d".to_string()]), (Lateral, true, vec!["c".to_string()])]);
    }

    #[test]
    fn what_bears_on_it_is_a_reason_until_it_is_bearing() {
        let mut a = wall("a", &[]);
        assert_eq!(looks_bearing(&a), None);
        a.links.push(LinkDto { meaning: "rel.bears_on".into(), word: "Carries".into(), to: "f".into(), to_name: "Floor 1".into(), own: false, face: String::new() });
        assert_eq!(looks_bearing(&a).unwrap(), "Floor 1 bears on it, so it may be bearing.");
        a.systems.push(SystemFunction::Bearing);
        assert_eq!(looks_bearing(&a), None);
    }
}
