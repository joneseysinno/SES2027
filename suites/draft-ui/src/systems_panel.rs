//! What the picked thing is in (ADR 0144, 0188): its systems, each one link
//! on or off, and the assembly it is part of. A wall, a shape someone pulled
//! and a whole assembly are all put in the same way, so this is one panel.

use dioxus::prelude::*;
use ses_ports::{NodeRef, SystemFunction};
use ses_ui::{use_action, use_api};
use suite_draft::client;
use suite_draft::dto::*;

/// "Bearing, Lateral", or nothing for a thing in no system.
pub fn words(of: &[SystemFunction], systems: &[DrawnSystemDto]) -> String {
    systems.iter().filter(|s| of.contains(&s.id)).map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")
}

/// What bears on a thing that is in no system that works as bearing yet: a
/// reason to put it in one. Never done for the engineer.
pub fn looks_bearing(t: &DrawnThingDto, systems: &[DrawnSystemDto]) -> Option<String> {
    let bearing = SystemFunction::bearing();
    if systems.iter().any(|s| s.like == bearing && t.systems.contains(&s.id)) {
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
    let mut all: Vec<SystemFunction> = others.iter().chain([t]).flat_map(|o| o.systems.iter().cloned()).collect();
    all.sort();
    all.dedup();
    all.into_iter()
        .filter_map(|f| {
            let on = t.systems.contains(&f);
            let ids: Vec<String> = others.iter().filter(|o| o.systems.contains(&f) != on).map(|o| o.id.clone()).collect();
            (!ids.is_empty()).then_some((f, on, ids))
        })
        .collect()
}

/// What is picked, as far as its systems and assembly go.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Subject {
    /// A thing's id, a piece's key or an assembly's id.
    pub id: String,
    pub name: String,
    pub systems: Vec<SystemFunction>,
    pub part_of: Option<String>,
}

/// The picked one of `d`: a thing that may join, a piece or an assembly. An
/// assembly is in a system when everything in it is.
pub fn subject(d: &DrawnDto, id: &str) -> Option<Subject> {
    if let Some(t) = d.things.iter().find(|t| t.id == id) {
        return t.can_join.then(|| Subject { id: t.id.clone(), name: t.name.clone(), systems: t.systems.clone(), part_of: t.part_of.clone() });
    }
    if let Some(p) = d.pieces.iter().find(|p| p.id == id) {
        return Some(Subject { id: p.id.clone(), name: p.name.clone(), systems: p.systems.clone(), part_of: p.part_of.clone() });
    }
    let a = d.assemblies.iter().find(|a| a.id == id)?;
    let inside = within(d, id);
    let has = |f: &SystemFunction| {
        let in_it = |m: &String| d.things.iter().find(|t| t.id == *m).map(|t| &t.systems).or_else(|| d.pieces.iter().find(|p| p.id == *m).map(|p| &p.systems)).is_some_and(|l| l.contains(f));
        !inside.is_empty() && inside.iter().all(in_it)
    };
    let systems = d.systems.iter().map(|s| s.id.clone()).filter(|f| has(f)).collect();
    Some(Subject { id: a.id.clone(), name: a.name.clone(), systems, part_of: a.part_of.clone() })
}

/// The things and pieces in assembly `id`, however deep.
pub fn within(d: &DrawnDto, id: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut next = vec![id.to_string()];
    let mut seen = Vec::new();
    while let Some(a) = next.pop() {
        if seen.contains(&a) {
            continue;
        }
        let here = |p: &Option<String>| p.as_deref() == Some(a.as_str());
        out.extend(d.things.iter().filter(|t| here(&t.part_of)).map(|t| t.id.clone()));
        out.extend(d.pieces.iter().filter(|p| here(&p.part_of)).map(|p| p.id.clone()));
        next.extend(d.assemblies.iter().filter(|x| here(&x.part_of)).map(|x| x.id.clone()));
        seen.push(a);
    }
    out
}

/// Assemblies `id` can go in: any but itself and what is inside it.
fn may_hold<'a>(d: &'a DrawnDto, id: &str) -> Vec<&'a DrawnAssemblyDto> {
    let outward = |a: &str| std::iter::successors(Some(a.to_string()), |a| d.assemblies.iter().find(|x| x.id == *a)?.part_of.clone()).take(d.assemblies.len() + 1);
    d.assemblies.iter().filter(|a| !outward(&a.id).any(|x| x == id)).collect()
}

/// Wait until what was pulled is saved, so the server knows the piece.
pub async fn saved<T>(doc: Option<ses_ui::Doc<T>>) -> Result<(), ses_ui::ApiError>
where
    T: Clone + PartialEq + serde::Serialize + serde::de::DeserializeOwned + 'static,
{
    let Some(d) = doc else { return Ok(()) };
    if d.pending() {
        d.flush();
    }
    for _ in 0..100 {
        if !d.pending() {
            return Ok(());
        }
        ses_ui::sleep(std::time::Duration::from_millis(50)).await;
    }
    Err(ses_ui::ApiError { status: 0, message: "The last change is not saved yet. Try again in a moment".into() })
}

#[component]
pub fn SystemsPanel(
    project: String,
    drawn: DrawnDto,
    picked: Subject,
    #[props(default)] pulled: Option<ses_ui::Doc<DrawingDto>>,
    on_changed: EventHandler<()>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let mut said = use_signal(Vec::<String>::new);
    let revision = drawn.revision;
    let (move_api, move_project) = (api.clone(), project.clone());
    let send = move |sets: Vec<(SystemFunction, bool, Vec<String>)>| {
        let Ok(pid) = project.parse::<NodeRef>() else { return };
        let api = api.clone();
        action.run(async move {
            saved(pulled).await?;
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
    let id = picked.id.clone();
    let put_in = move |into: String| {
        let Ok(pid) = move_project.parse::<NodeRef>() else { return };
        let (api, things) = (move_api.clone(), vec![id.clone()]);
        action.run(async move {
            saved(pulled).await?;
            client::move_into_assembly(&api, pid, &MoveIntoAssembly { revision, things, into: (!into.is_empty()).then_some(into) }).await?;
            on_changed.call(());
            Ok(())
        });
    };
    let thing = drawn.things.iter().find(|t| t.id == picked.id);
    let rest = thing.map(|t| others(t, &drawn.things)).unwrap_or_default();
    let n = rest.len();
    let all = thing.map(|t| same_as(t, &rest)).unwrap_or_default();
    let homes = may_hold(&drawn, &picked.id);
    let home = picked.part_of.clone().unwrap_or_default();
    rsx! {
        div { class: "dw3-part",
            div { class: "dw3-head",
                strong { "Systems" }
                span { class: "dw3-note", if picked.systems.is_empty() { "in none yet" } else { "what it is for" } }
            }
            div { class: "dw3-pick",
                for s in drawn.systems.iter().cloned() {
                    {
                        let on = picked.systems.contains(&s.id);
                        let send = send.clone();
                        let id = picked.id.clone();
                        let f = s.id.clone();
                        rsx! {
                            button { key: "{s.id.id()}", class: if on { "dw-chip on" } else { "dw-chip" },
                                title: "{s.about}. One thing can be in several.",
                                "aria-pressed": if on { "true" } else { "false" },
                                disabled: action.busy(),
                                onclick: move |_| send(vec![(f.clone(), !on, vec![id.clone()])]),
                                if on { "✓ {s.name}" } else { "{s.name}" }
                            }
                        }
                    }
                }
            }
            if let Some(why) = thing.and_then(|t| looks_bearing(t, &drawn.systems)) {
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
            if !homes.is_empty() {
                label { class: "dw3-row", style: "align-items: center; margin-top: 8px",
                    span { "Part of" }
                    select { style: "min-width: 0; max-width: 62%; height: 32px", disabled: action.busy(), onchange: move |e| put_in(e.value()),
                        option { value: "", selected: home.is_empty(), "No assembly" }
                        for a in homes {
                            option { key: "{a.id}", value: "{a.id}", selected: a.id == home, "{a.name}" }
                        }
                    }
                }
            }
            for (k, n) in said().iter().enumerate() {
                div { key: "n{k}", class: "dw3-note", "{n}" }
            }
            {action.error()}
        }
    }
}

/// Rename a system someone named or an assembly, or take it away.
#[component]
pub fn NamedPanel(
    project: String,
    id: String,
    name: String,
    revision: u64,
    what: &'static str,
    /// A system: what it takes in by itself (ADR 0207).
    #[props(default)]
    takes: Option<Vec<String>>,
    on_changed: EventHandler<()>,
) -> Element {
    let api = use_api();
    let action = use_action();
    let was = name.clone();
    let (takes_project, takes_id) = (project.clone(), id.clone());
    let mut typed = use_signal(|| name);
    let change = use_callback(move |to: Option<String>| {
        let Ok(pid) = project.parse::<NodeRef>() else { return };
        let (api, id) = (api.clone(), id.clone());
        action.run(async move {
            client::change_named(&api, pid, &id, &ChangeNamed { revision, name: to }).await?;
            on_changed.call(());
            Ok(())
        });
    });
    let (api, project, id) = (use_api(), takes_project, takes_id);
    let take = use_callback(move |any_size: Option<bool>| {
        let Ok(pid) = project.parse::<NodeRef>() else { return };
        let (api, id) = (api.clone(), id.clone());
        action.run(async move {
            client::system_takes(&api, pid, &id, &SystemTakes { revision, any_size }).await?;
            on_changed.call(());
            Ok(())
        });
    });
    let new = typed().trim().to_string();
    rsx! {
        div { class: "dw3-pick", style: "align-items: center",
            ses_ui::EngineerInput { compact: true, placeholder: "Name", text: typed(), on_text: move |t: String| typed.set(t) }
            button { class: "dw-chip", disabled: action.busy() || new.is_empty() || new == was, onclick: move |_| change.call(Some(typed.peek().clone())), "Rename" }
            button { class: "dw-chip", title: "Only the {what} goes. What is in it stays in the model", disabled: action.busy(), onclick: move |_| change.call(None), "Take apart" }
        }
        match takes.as_deref() {
            Some([]) => rsx! {
                div { class: "dw3-pick", style: "align-items: center",
                    button { class: "dw-chip", disabled: action.busy(), title: "Every piece of the same type and size as what is in it, now and later", onclick: move |_| take.call(Some(false)), "Take in all like these" }
                    button { class: "dw-chip", disabled: action.busy(), title: "Every piece of the same type as what is in it, now and later", onclick: move |_| take.call(Some(true)), "In any size" }
                }
            },
            Some(l) => rsx! {
                p { class: "dw3-note", {format!("Takes in every: {}", l.join("; "))} }
                div { class: "dw3-pick",
                    button { class: "dw-chip", disabled: action.busy(), title: "What is in it stays", onclick: move |_| take.call(None), "Stop taking them in" }
                }
            },
            None => rsx! {},
        }
        {action.error()}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn systems() -> Vec<DrawnSystemDto> {
        [("bearing", "Bearing"), ("lateral", "Lateral")].map(|(id, name)| DrawnSystemDto { id: SystemFunction::new(id), name: name.into(), about: String::new(), like: SystemFunction::new(id) }).into()
    }

    fn wall(id: &str, systems: &[SystemFunction]) -> DrawnThingDto {
        let mut t = crate::nest::tests::thing(id, "wall", "wall/wood-2x6-16");
        t.systems = systems.to_vec();
        t
    }

    #[test]
    fn the_others_are_given_only_what_differs() {
        let (bearing, lateral) = (SystemFunction::bearing(), SystemFunction::lateral());
        let a = wall("a", &[lateral.clone()]);
        let all = vec![a.clone(), wall("b", &[lateral.clone()]), wall("c", &[]), wall("d", &[bearing.clone(), lateral.clone()])];
        let rest = others(&a, &all);
        assert_eq!(rest.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["c", "d"]);
        assert_eq!(same_as(&a, &rest), vec![(bearing, false, vec!["d".to_string()]), (lateral, true, vec!["c".to_string()])]);
    }

    #[test]
    fn what_bears_on_it_is_a_reason_until_it_is_bearing() {
        let mut a = wall("a", &[]);
        assert_eq!(looks_bearing(&a, &systems()), None);
        a.links.push(LinkDto { meaning: "rel.bears_on".into(), word: "Carries".into(), to: "f".into(), to_name: "Floor 1".into(), own: false, face: String::new() });
        assert_eq!(looks_bearing(&a, &systems()).unwrap(), "Floor 1 bears on it, so it may be bearing.");
        // One a person named that works as bearing counts too.
        let mut l = systems();
        l.push(DrawnSystemDto { id: SystemFunction::new("84.7"), name: "Porch".into(), about: String::new(), like: SystemFunction::bearing() });
        a.systems.push(SystemFunction::new("84.7"));
        assert_eq!(looks_bearing(&a, &l), None);
    }

    #[test]
    fn an_assembly_is_in_a_system_when_all_in_it_is_and_never_goes_inside_itself() {
        let lateral = SystemFunction::lateral();
        let mut d = DrawnDto { systems: systems(), things: vec![wall("a", &[lateral.clone()]), wall("b", &[])], ..DrawnDto::default() };
        let group = |id: &str, of: Option<&str>| DrawnAssemblyDto { id: id.into(), name: id.into(), part_of: of.map(String::from) };
        d.assemblies = vec![group("outer", None), group("inner", Some("outer")), group("other", None)];
        d.things[0].part_of = Some("inner".into());
        d.things[1].part_of = Some("outer".into());
        assert_eq!(subject(&d, "inner").unwrap().systems, [lateral.clone()]);
        assert!(subject(&d, "outer").unwrap().systems.is_empty());
        assert_eq!(within(&d, "outer"), ["b", "a"]);
        assert_eq!(may_hold(&d, "outer").iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["other"]);
        assert_eq!(may_hold(&d, "a").len(), 3);
    }
}
