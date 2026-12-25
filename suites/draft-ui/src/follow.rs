//! Following a system (ADR 0188): the bar over the model that steps through
//! it, the same steps as a list, and the bar that gathers what goes in a new
//! assembly or system. The window holds the state and does the work.

use dioxus::prelude::*;
use ses_ports::SystemFunction;
use suite_draft::dto::{DrawnSystemDto, FollowDto, FollowedDto};

use crate::docks::Icon;

/// A system being followed, at one of its steps.
#[derive(Clone, PartialEq, Debug)]
pub struct Walking {
    pub system: SystemFunction,
    pub path: FollowDto,
    pub at: usize,
    /// Only the steps so far are shown.
    pub alone: bool,
}

impl Walking {
    pub fn step(&self) -> &[FollowedDto] {
        self.path.steps.get(self.at).map(Vec::as_slice).unwrap_or_default()
    }

    /// What this step lights up.
    pub fn lit(&self) -> Vec<String> {
        self.step().iter().map(|t| t.id.clone()).collect()
    }

    /// Everything up to and with this step.
    pub fn so_far(&self) -> Vec<String> {
        self.path.steps.iter().take(self.at + 1).flatten().map(|t| t.id.clone()).collect()
    }

    /// The same system read again after a change: as near this step as it
    /// goes.
    pub fn again(mut self, path: FollowDto) -> Walking {
        self.at = self.at.min(path.steps.len().saturating_sub(1));
        self.path = path;
        self
    }
}

/// The system after `now` in the list, which is where Next goes from the
/// last step.
pub fn after<'a>(systems: &'a [DrawnSystemDto], now: &SystemFunction) -> Option<&'a DrawnSystemDto> {
    let i = systems.iter().position(|s| s.id == *now)?;
    systems.get(i + 1)
}

/// "4 of Wall, 2x6 @ 16; Column P1; and 6 more". Names have commas.
pub fn named(l: &[FollowedDto]) -> String {
    let mut names: Vec<(&str, usize)> = Vec::new();
    for t in l {
        match names.iter_mut().find(|n| n.0 == t.name) {
            Some(n) => n.1 += 1,
            None => names.push((&t.name, 1)),
        }
    }
    let say = |(name, n): &(&str, usize)| if *n > 1 { format!("{n} of {name}") } else { name.to_string() };
    let shown: Vec<String> = names.iter().take(2).map(say).collect();
    let more: usize = names.iter().skip(2).map(|n| n.1).sum();
    if more == 0 { shown.join("; ") } else { format!("{}; and {more} more", shown.join("; ")) }
}

/// What a new assembly or system is being made of.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Gather {
    /// The shipped system it works as; None for an assembly.
    pub like: Option<SystemFunction>,
    pub name: String,
    /// Ids, and what each is called.
    pub things: Vec<(String, String)>,
    /// A system: it takes in every other one like these, now and later.
    pub alike: bool,
}

const BACK: &str = "M15 4l-8 8 8 8";
const NEXT: &str = "M9 4l8 8-8 8";

#[component]
pub fn FollowBar(walk: Walking, then: Option<String>, on_step: EventHandler<isize>, on_alone: EventHandler<()>, on_close: EventHandler<()>) -> Element {
    let n = walk.path.steps.len();
    let last = walk.at + 1 >= n;
    let next = match (&then, last) {
        (Some(s), true) => format!("Then {}", s.to_lowercase()),
        (None, true) => "The last step".to_string(),
        _ => "Next step".to_string(),
    };
    rsx! {
        div { class: "dk-follow", role: "group", "aria-label": "Following {walk.path.name}", "data-follow": "1",
            button { "aria-label": "Step back", title: "Step back (left arrow)", disabled: walk.at == 0, onclick: move |_| on_step.call(-1), Icon { d: BACK } }
            div { class: "what", "aria-live": "polite",
                if n == 0 {
                    b { "{walk.path.name}" }
                    span { "Nothing in it is linked yet. Put things in it, or draw what they rest on." }
                } else {
                    b { "{walk.path.name}, step {walk.at + 1} of {n}" }
                    span { {named(walk.step())} }
                }
            }
            button { "aria-label": "{next}", title: "{next} (right arrow)", disabled: last && then.is_none(), onclick: move |_| on_step.call(1),
                if last && then.is_some() { span { "{next}" } }
                Icon { d: NEXT }
            }
            button { class: if walk.alone { "on" } else { "" }, "aria-pressed": if walk.alone { "true" } else { "false" }, "aria-label": "Only the steps so far", title: "Only the steps so far, or all of the model",
                onclick: move |_| on_alone.call(()), Icon { d: "M3 3l18 18M2 12c5-7 15-7 20 0M9 18c5 1 10-2 13-6" }
            }
            button { "aria-label": "Stop following", title: "Stop following (Esc)", onclick: move |_| on_close.call(()), "✕" }
        }
    }
}

/// The same steps as a list, and what could not be put in order.
#[component]
pub fn FollowList(walk: Walking, on_go: EventHandler<usize>, on_pick: EventHandler<String>) -> Element {
    let odd = [
        ("In a circle", "Each hands on to the next and back, so none of them comes first", &walk.path.loops),
        ("Not linked", "In the system, but linked to nothing it passes through", &walk.path.loose),
    ];
    // Before anything is put in it, saying so of every one says nothing.
    let some = walk.path.steps.iter().flatten().any(|t| t.inside);
    let as_said = |t: &FollowedDto| FollowedDto { inside: t.inside || !some, ..t.clone() };
    rsx! {
        for (i, s) in walk.path.steps.iter().enumerate() {
            button { key: "s{i}", class: if i == walk.at { "dk-row on" } else { "dk-row" }, "aria-current": if i == walk.at { "step" } else { "false" }, onclick: move |_| on_go.call(i),
                span { "{i + 1}. {named(s)}" }
                i { "{s.len()}" }
            }
            if i == walk.at {
                for t in s.iter().map(as_said) {
                    Followed { key: "t{t.id}", t, on_pick }
                }
            }
        }
        for (title, why, l) in odd.into_iter().filter(|o| !o.2.is_empty()) {
            h4 { key: "{title}", title: "{why}", "{title} ({l.len()})" }
            for t in l.iter().cloned() {
                Followed { key: "{title}{t.id}", t, on_pick }
            }
        }
    }
}

#[component]
fn Followed(t: FollowedDto, on_pick: EventHandler<String>) -> Element {
    let note = match (t.inside, t.to.as_slice()) {
        (false, _) => "not in this system".to_string(),
        (_, []) => String::new(),
        (_, [one]) => format!("to {one}"),
        (_, l) => format!("to {} things", l.len()),
    };
    let to = t.to.join(", ");
    rsx! {
        button { class: "dk-row", style: "padding-left: 34px", title: if to.is_empty() { "Pick it" } else { "Hands on to {to}" }, onclick: move |_| on_pick.call(t.id.clone()),
            span { "{t.name}" }
            i { "{note}" }
        }
    }
}

/// Click what goes in it, name it, make it.
#[component]
pub fn GatherBar(
    gather: Gather,
    /// The shipped systems a new one can work as.
    systems: Vec<DrawnSystemDto>,
    /// What the library calls one assembly's level ("Assemblies").
    assemblies: String,
    busy: bool,
    on_change: EventHandler<Gather>,
    on_make: EventHandler<()>,
    on_close: EventHandler<()>,
) -> Element {
    let system = gather.like.is_some();
    let ready = !busy && !gather.name.trim().is_empty() && (system || !gather.things.is_empty());
    let g = gather.clone();
    rsx! {
        div { class: "dk-follow gather", role: "group", "aria-label": if system { "New system" } else { "New assembly" },
            div { class: "line",
                ses_ui::EngineerInput { compact: true, placeholder: if system { "Name the system" } else { "Name it" }, text: gather.name.clone(), on_text: { let g = g.clone(); move |name: String| on_change.call(Gather { name, ..g.clone() }) } }
                button { class: "make", disabled: !ready, onclick: move |_| on_make.call(()), if busy { "Making…" } else { "Make" } }
                button { "aria-label": "Cancel", title: "Cancel (Esc)", onclick: move |_| on_close.call(()), "✕" }
            }
            if system {
                div { class: "chips",
                    span { "Works as" }
                    for s in systems {
                        {
                            let g = g.clone();
                            let on = gather.like.as_ref() == Some(&s.id);
                            rsx! { button { key: "{s.id.id()}", class: if on { "dw-chip on" } else { "dw-chip" }, title: "{s.about}", "aria-pressed": if on { "true" } else { "false" }, onclick: move |_| on_change.call(Gather { like: Some(s.id.clone()), ..g.clone() }), "{s.name}" } }
                        }
                    }
                }
            }
            if system && !gather.things.is_empty() {
                div { class: "chips",
                    button { class: if gather.alike { "dw-chip on" } else { "dw-chip" }, title: "Same type and same sizes, wherever it is drawn", "aria-pressed": if gather.alike { "true" } else { "false" },
                        onclick: { let g = g.clone(); move |_| on_change.call(Gather { alike: !g.alike, ..g.clone() }) },
                        if gather.alike { "✓ And every other one like these, now and later" } else { "And every other one like these, now and later" }
                    }
                }
            }
            div { class: "chips",
                if gather.things.is_empty() {
                    span { "Click what goes in it, in the model or in a list. {assemblies} can go in too." }
                }
                for (i, (id, name)) in gather.things.iter().enumerate() {
                    {
                        let g = g.clone();
                        rsx! { button { key: "{id}", class: "dw-chip", title: "Leave it out", onclick: move |_| { let mut g = g.clone(); g.things.remove(i); on_change.call(g); }, "{name} ✕" } }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ids: &[&str]) -> Vec<FollowedDto> {
        ids.iter().map(|i| FollowedDto { id: i.to_string(), name: i.to_uppercase(), inside: true, to: vec![] }).collect()
    }

    #[test]
    fn a_step_is_lit_and_the_ones_behind_it_stay() {
        let path = FollowDto { name: "Bearing".into(), steps: vec![at(&["roof"]), at(&["a", "b"]), at(&["pad"])], ..FollowDto::default() };
        let mut w = Walking { system: SystemFunction::bearing(), path, at: 1, alone: true };
        assert_eq!((w.lit().join(" "), w.so_far().join(" ")), ("a b".into(), "roof a b".into()));
        w.at = 2;
        // The pad was deleted meanwhile.
        let w = w.again(FollowDto { steps: vec![at(&["roof"]), at(&["a", "b"])], ..FollowDto::default() });
        assert_eq!(w.lit().join(" "), "a b");
        assert!(w.again(FollowDto::default()).lit().is_empty());
        assert_eq!(named(&at(&["a", "b", "c", "d"])), "A; B; and 2 more");
        assert_eq!(named(&at(&["a", "b", "a"])), "2 of A; B");
    }

    #[test]
    fn after_bearing_comes_lateral() {
        let s = |id: &str| DrawnSystemDto { id: SystemFunction::new(id), name: id.into(), about: String::new(), like: SystemFunction::new(id) };
        let l = [s("bearing"), s("lateral")];
        assert_eq!(after(&l, &SystemFunction::bearing()).unwrap().name, "lateral");
        assert_eq!(after(&l, &SystemFunction::lateral()), None);
    }
}
