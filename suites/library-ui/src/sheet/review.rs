//! Running a review over a set (ADR 0230): what is said about a mark, where
//! it stands and whose it is, and the list of marks with its filters.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ports::{NodeRef, spaces};
use ses_ui::{Button, Choice, ChoiceEntry, Directory, PersonName, TextEntry, person_name, stamp, use_directory, use_principal};
use suite_library::markup::*;

use super::in_pdf::drew;

pub(super) const CSS: &str = r#"
.sh-reply { padding: 4px 0 4px 8px; border-left: 2px solid var(--accent); overflow-wrap: anywhere; }
.sh-reply.off { border-left-color: var(--line); }
.sh-reply p { margin: 0 0 2px; white-space: pre-wrap; }
.sh-reply .off-line { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.sh-state { display: inline-block; padding: 0 6px; margin-right: 4px; border-radius: 8px; font-size: 11px; font-weight: 600; background: var(--info-bg); color: var(--info-text); }
.sh-state.open { background: #fdecd2; color: #8a4b00; }
.sh-state.resolved { background: #dcf3e1; color: #1c6b34; }
.sh-state.check { background: #fde2e2; color: #9b1c1c; }
.sh-fit { border-left: 3px solid #d97706; padding: 4px 0 4px 8px; }
.sh-filter { display: flex; flex-direction: column; gap: 4px; padding: 0 8px 8px; }
"#;

/// Who drew a mark, by name.
pub(super) fn drawn_by(m: &MarkDto, directory: &Directory) -> String {
    m.came.as_ref().map_or_else(|| person_name(directory, &m.author), drew)
}

/// Which marks the list shows. The others fade on the sheet.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Filter {
    /// Of the whole set, not of one sheet.
    pub whole: bool,
    standing: Standing,
    /// Drawn by, as shown: people named in a PDF have no account here.
    by: Option<String>,
    goes_to: GoesTo,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Standing {
    #[default]
    Any,
    /// Open or answered: someone still has a move to make.
    Unresolved,
    Is(Status),
    /// Carried here, and the drawing may have changed under it.
    Misfit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum GoesTo {
    #[default]
    Any,
    Nobody,
    Person(NodeRef),
}

impl Filter {
    pub fn picks(&self, m: &MarkDto, by: &str) -> bool {
        let standing = match self.standing {
            Standing::Any => true,
            Standing::Unresolved => matches!(m.status, Status::Open | Status::Answered),
            Standing::Is(s) => m.status == s,
            Standing::Misfit => m.fit != Fit::Fits,
        };
        let goes_to = match self.goes_to {
            GoesTo::Any => true,
            GoesTo::Nobody => m.assigned.is_none(),
            GoesTo::Person(p) => m.assigned == Some(p),
        };
        standing && goes_to && self.by.as_ref().is_none_or(|b| b == by)
    }

    /// The carried marks of the whole set whose place needs a look.
    pub fn misfits() -> Self {
        Self { whole: true, standing: Standing::Misfit, ..Self::default() }
    }

    /// Whether it leaves any mark out.
    pub fn narrows(&self) -> bool {
        *self != Self { whole: self.whole, ..Self::default() }
    }
}

/// The filters over the list. `by`: everyone who drew a mark on the set.
#[component]
pub(super) fn Filters(filter: Signal<Filter>, team: Vec<NodeRef>, by: Vec<String>) -> Element {
    let mut filter = filter;
    let directory = use_directory();
    let me = use_principal().person;
    let now = filter();
    let mut standings = vec![Choice::new("", "Any status"), Choice::new("unresolved", "Not resolved")];
    standings.extend(Status::ALL.map(|s| Choice::new(s.id(), s.label())));
    standings.push(Choice::new("misfit", "Place to check"));
    let standing = match now.standing {
        Standing::Any => "",
        Standing::Unresolved => "unresolved",
        Standing::Is(s) => s.id(),
        Standing::Misfit => "misfit",
    };
    let mut people = vec![Choice::new("", "Assigned to anyone or nobody"), Choice::new("me", "Assigned to me"), Choice::new("nobody", "Assigned to nobody")];
    people.extend(team.iter().filter(|p| **p != me).map(|p| Choice::new(p.to_string(), format!("Assigned to {}", person_name(&directory, p)))));
    let goes_to = match now.goes_to {
        GoesTo::Any => String::new(),
        GoesTo::Nobody => "nobody".into(),
        GoesTo::Person(p) if p == me => "me".into(),
        GoesTo::Person(p) => p.to_string(),
    };
    let mut drawers = vec![Choice::new("", "Drawn by anyone")];
    drawers.extend(by.iter().map(|b| Choice::new(format!("={b}"), format!("Drawn by {b}"))));
    rsx! {
        div { class: "sh-filter",
            div { class: "sh-tools", style: "margin: 0",
                Button { small: true, primary: !now.whole, onclick: move |_| filter.write().whole = false, "This sheet" }
                Button { small: true, primary: now.whole, onclick: move |_| filter.write().whole = true, "Whole set" }
                span { class: "grow" }
                if now.narrows() {
                    Button { small: true, onclick: move |_| filter.with_mut(|f| *f = Filter { whole: f.whole, ..Default::default() }), "Show all" }
                }
            }
            ChoiceEntry { compact: true, choice: standing.to_string(), choices: standings,
                on_choice: move |id: String| filter.write().standing = match id.as_str() {
                    "unresolved" => Standing::Unresolved,
                    "misfit" => Standing::Misfit,
                    id => Status::of(id).map_or(Standing::Any, Standing::Is),
                } }
            ChoiceEntry { compact: true, choice: goes_to, choices: people,
                on_choice: move |id: String| filter.write().goes_to = match id.as_str() {
                    "me" => GoesTo::Person(me),
                    "nobody" => GoesTo::Nobody,
                    id => id.parse().map_or(GoesTo::Any, GoesTo::Person),
                } }
            ChoiceEntry { compact: true, choice: now.by.as_ref().map(|b| format!("={b}")).unwrap_or_default(), choices: drawers,
                on_choice: move |id: String| filter.write().by = id.strip_prefix('=').map(str::to_string) }
        }
    }
}

/// One mark in the list.
#[component]
pub(super) fn Row(row: ReviewRow, by: String, on: bool, whole: bool, onclick: EventHandler<()>) -> Element {
    let m = &row.mark;
    let said = m.replies.iter().filter(|r| !r.removed).count();
    rsx! {
        button { r#type: "button", class: if on { "sh-row on" } else { "sh-row" }, onclick: move |_| onclick.call(()),
            i { style: "background:{m.shape.color}" }
            span { class: "t",
                if m.status != Status::Plain { span { class: "sh-state {m.status.id()}", {m.status.label()} } }
                if m.fit != Fit::Fits { span { class: "sh-state check", title: m.fit.says(), "Check place" } }
                "{row.says}"
                br {}
                span { class: "w",
                    if whole { "Sheet {row.page} · " }
                    "{by} · {stamp(m.made_ms)}"
                    if said > 0 { {if said == 1 { " · 1 reply".to_string() } else { format!(" · {said} replies") }} }
                    if let Some(who) = m.assigned { " · for " PersonName { id: who } }
                }
            }
        }
    }
}

/// Replies begun and not sent, by mark: looking at another mark in between
/// loses nothing.
pub(super) type Begun = Signal<BTreeMap<NodeRef, String>>;

/// What is said about a mark, where it stands and who should deal with it.
#[component]
pub(super) fn Talk(mark: MarkDto, team: Vec<NodeRef>, can_change: bool, begun: Begun, on_change: EventHandler<What>) -> Element {
    let directory = use_directory();
    let mut begun = begun;
    let id = mark.id;
    let typed = begun.read().get(&id).cloned().unwrap_or_default();
    let mut people = vec![Choice::new("", "Nobody")];
    // Someone who left the project stays named until it goes to another.
    let gone = mark.assigned.filter(|p| !team.contains(p));
    people.extend(team.iter().chain(&gone).map(|p| Choice::new(p.to_string(), person_name(&directory, p))));
    let edit = move |e: MarkEdit| on_change.call(What::Edit(e));
    let send = move |_| {
        let text = begun.peek().get(&id).map(|t| t.trim().to_string()).unwrap_or_default();
        if !text.is_empty() {
            on_change.call(What::Reply { id: NodeRef::new(spaces::SHEET_REPLY.id, rand::random()), text });
            begun.write().remove(&id);
        }
    };
    rsx! {
        if can_change {
            div { class: "sh-value", span { "Status" }
                ChoiceEntry { compact: true, choice: mark.status.id().to_string(), choices: Status::ALL.map(|s| Choice::new(s.id(), s.label())).to_vec(),
                    on_choice: move |id: String| edit(MarkEdit { status: Status::of(&id), ..Default::default() }) } }
            div { class: "sh-value", span { "Assigned to" }
                ChoiceEntry { compact: true, choice: mark.assigned.map(|p| p.to_string()).unwrap_or_default(), choices: people,
                    on_choice: move |id: String| edit(MarkEdit { assign: Some(Assign { person: id.parse().ok() }), ..Default::default() }) } }
        } else {
            if mark.status != Status::Plain { p { "Status: {mark.status.label()}" } }
            if let Some(who) = mark.assigned { p { "Assigned to " PersonName { id: who } } }
        }
        for r in mark.replies.iter().cloned() {
            div { key: "{r.id}", class: if r.removed { "sh-reply off" } else { "sh-reply" },
                if !r.removed { p { "{r.text}" } }
                div { class: "off-line",
                    span { class: "muted",
                        if r.removed { "Reply taken off by " PersonName { id: r.last } }
                        else if let Some(came) = &r.came { "{drew(came)} · {stamp(r.made_ms)}" }
                        else { PersonName { id: r.by } " · {stamp(r.made_ms)}" }
                    }
                    if can_change {
                        Button { small: true, onclick: move |_| on_change.call(What::ReplyOff { id: r.id, off: !r.removed }), if r.removed { "Put back" } else { "Take off" } }
                    }
                }
            }
        }
        if can_change {
            div { class: "sh-answer",
                TextEntry { text: typed.clone(), placeholder: "Reply", multiline: true, on_text: move |t: String| { begun.write().insert(id, t); } }
                Button { small: true, disabled: typed.trim().is_empty(), onclick: send, "Reply" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_narrow_together() {
        let (ada, bea) = (NodeRef::new(1, 1), NodeRef::new(1, 2));
        let shape = Shape::new(MarkKind::Pen, vec![[0.0, 0.0], [1.0, 1.0]]);
        let mark = |status, assigned| MarkDto { status, assigned, ..MarkDto::new(NodeRef::new(90, 1), shape.clone(), ada, 0) };
        let all = [mark(Status::Plain, None), mark(Status::Open, Some(bea)), mark(Status::Answered, None), mark(Status::Resolved, Some(bea))];
        let count = |f: &Filter| all.iter().filter(|m| f.picks(m, "Ada")).count();
        let any = Filter::default();
        assert_eq!((count(&any), any.narrows()), (4, false));
        let left = Filter { standing: Standing::Unresolved, ..Default::default() };
        assert_eq!((count(&left), left.narrows()), (2, true));
        assert_eq!(count(&Filter { goes_to: GoesTo::Person(bea), ..left.clone() }), 1);
        assert_eq!(count(&Filter { goes_to: GoesTo::Nobody, ..Default::default() }), 2);
        assert_eq!(count(&Filter { by: Some("Bo".into()), ..left }), 0);
        assert!(!Filter { whole: true, ..Default::default() }.narrows());
    }
}
