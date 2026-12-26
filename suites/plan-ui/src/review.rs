//! The review desk (ADR 0141): my approvals on every project, and one page
//! with what a single decision needs. One is open at a time on purpose.

use dioxus::prelude::*;
use ses_ports::fmt::local_date;
use ses_ports::{NodeRef, Piece};
use ses_ui::{
    Badge, Banner, Button, Commands, EmptyState, EngineerInput, InputButton, Page, PersonName, Pod, Stat, Stats,
    Tone, project_path, reload, show, use_action, use_api, use_get, use_principal,
};
use suite_plan::client;
use suite_plan::dto::{
    Decide, Decision, LeaveReview, Passed, ReviewDto, ReviewGroup, ReviewItem, Seen, Since, SinceKind,
};

use crate::timer::local_offset_minutes;
use crate::widgets::{plural, short_date};

pub(crate) fn review_path(task: NodeRef) -> String {
    format!("/planning/review/{task}")
}

const DESK: &str = "/planning/review";

/// The ones to act on, in the desk's order.
fn needs_me(list: &[ReviewItem]) -> Vec<NodeRef> {
    list.iter()
        .filter(|r| matches!(r.group, ReviewGroup::Changed | ReviewGroup::Ready))
        .map(|r| r.task.id)
        .collect()
}

/// Where to go once `here` is dealt with: the next one, or round to the first.
fn next_after(queue: &[NodeRef], here: NodeRef) -> Option<NodeRef> {
    let at = queue.iter().position(|t| *t == here).map(|i| i + 1).unwrap_or(0);
    queue.iter().cycle().skip(at).take(queue.len()).find(|t| **t != here).copied()
}

fn look_word(round: u32) -> String {
    match round {
        0 => "first look".into(),
        1 => "second look".into(),
        2 => "third look".into(),
        n => format!("look {}", n + 1),
    }
}

#[component]
pub fn ReviewDeskPage() -> Element {
    let items = use_get::<Vec<ReviewItem>>(client::reviews);
    rsx! { {show(items, |list| rsx! { Desk { items: list.clone() } })} }
}

#[component]
fn Desk(items: Vec<ReviewItem>) -> Element {
    let groups = [
        (ReviewGroup::Changed, "Changed after you approved", "Look at these first."),
        (ReviewGroup::Ready, "Ready for you", "The one holding up the most work is first."),
        (ReviewGroup::Coming, "On its way", "Nothing to do yet."),
        (ReviewGroup::SentBack, "Sent back", "They come back when the changes are made."),
    ];
    let of = |g: ReviewGroup| items.iter().filter(move |r| r.group == g).collect::<Vec<_>>();
    let ready = of(ReviewGroup::Ready);
    let hours: u32 = ready.iter().map(|r| r.task.hours).sum();
    rsx! {
        Page { title: "Review desk", subtitle: "Your approvals and stamps on every active project".to_string(),
            Stats {
                Stat { label: "Changed after you approved", value: of(ReviewGroup::Changed).len().to_string() }
                Stat { label: "Ready for you", value: ready.len().to_string() }
                Stat { label: "Estimated review time", value: format!("{hours} h") }
            }
            if items.is_empty() {
                Pod { EmptyState { message: "No approvals or stamps are assigned to you." } }
            }
            for (group, title, note) in groups {
                if !of(group).is_empty() {
                    Pod { key: "{title}", title: title.to_string(), note: note.to_string(),
                        table { class: "work-table",
                            colgroup { col { style: "width: 90px" } col {} col { style: "width: 190px" } col { style: "width: 150px" } }
                            tbody { for r in of(group) { DeskRow { key: "{r.task.id}", item: r.clone() } } }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn DeskRow(item: ReviewItem) -> Element {
    let nav = navigator();
    let to = review_path(item.task.id);
    let to2 = to.clone();
    let acts = matches!(item.group, ReviewGroup::Changed | ReviewGroup::Ready);
    let detail = match item.group {
        ReviewGroup::Changed => item.task.flow.changed.join("; "),
        ReviewGroup::Ready => {
            let mut out = vec![look_word(item.task.flow.round)];
            if item.holds_up > 0 {
                out.push(format!("holds up {}", plural(item.holds_up as usize, "step", "steps")));
            }
            out.push(format!("{} h estimated", item.task.hours));
            out.join(" · ")
        }
        ReviewGroup::Coming => format!("Waits for: {}", item.waiting.join(", ")),
        ReviewGroup::SentBack => match &item.asked {
            Some(e) => format!("Asked for: {}", e.says),
            None => format!("Waits for: {}", item.waiting.join(", ")),
        },
    };
    rsx! {
        tr { class: if item.task.late { "late" } else { "" },
            td { class: "mono nowrap", "{item.project.code}" }
            td { class: "clickable-cell", onclick: move |_| { nav.push(to.clone()); },
                div { b { "{item.project.name}" } " · {item.task.name}" }
                div { class: "muted", "{detail}" }
            }
            td { Status { item: item.clone() } }
            td { class: "right nowrap",
                if let Some(d) = item.task.due.as_ref().filter(|_| item.group != ReviewGroup::Changed) {
                    div { class: if item.task.late { "late-text" } else { "muted" }, "due {short_date(d)}" }
                }
                if acts { Button { small: true, primary: true, onclick: move |_| { nav.push(to2.clone()); }, "Review" } }
            }
        }
    }
}

#[component]
fn Status(item: ReviewItem) -> Element {
    match crate::flow::face(&item.task) {
        Some((text, tone)) => rsx! { Badge { text, tone } },
        None => rsx! {},
    }
}

#[component]
pub fn ReviewPage(task: ReadSignal<String>) -> Element {
    let page = use_get::<ReviewDto>(move || client::review(task()));
    let mine = use_get::<Vec<ReviewItem>>(move || {
        let _ = task();
        client::reviews()
    });
    let queue = match &*mine.read() {
        Some(Ok(list)) => needs_me(list),
        _ => Vec::new(),
    };
    // Moving on to the next one: never show the last one's page meanwhile.
    let other = matches!(&*page.read(), Some(Ok(r)) if r.item.task.id.to_string() != task());
    if other {
        return rsx! { div { class: "loading", "Loading…" } };
    }
    rsx! {
        {show(page, |r| rsx! {
            Review { key: "{r.item.task.id}", review: r.clone(), queue, on_stale: move |_| reload(page) }
        })}
    }
}

#[component]
fn Review(review: ReviewDto, queue: Vec<NodeRef>, on_stale: EventHandler<()>) -> Element {
    let api = use_api();
    let me = use_principal();
    let action = use_action();
    let nav = navigator();
    let mut note = use_signal(|| review.note.clone());

    let item = &review.item;
    let f = &item.task.flow;
    let id = item.task.id;
    let revision = item.task.revision;
    let code = item.project.code.clone();
    let stamp = f.rule.gate.as_ref().is_some_and(|g| g.stamp);
    let mine = item.task.assignee == Some(me.person);
    let given = f.passed != Passed::No;
    let changed = given && !f.changed.is_empty();
    let held = !f.held_by.is_empty();
    let early = !f.ready || f.needs.iter().any(|n| !n.met);
    let next = next_after(&queue, id);
    let place = queue.iter().position(|t| *t == id).map(|i| format!("{} of {}", i + 1, queue.len()));
    let offset = local_offset_minutes();
    let seen: Vec<Seen> = review.pieces.iter().map(Seen::of).collect();

    let go_on = move || {
        match next {
            Some(t) => nav.push(review_path(t)),
            None => nav.push(DESK),
        };
    };
    let decide = {
        let (api, seen) = (api.clone(), seen.clone());
        move |decision: Decision, reason: String| {
            let (api, seen) = (api.clone(), seen.clone());
            action.run(async move {
                let body = Decide { decision, reason, seen: Some(seen) };
                match client::decide(&api, id, revision, &body).await {
                    Ok(_) => {
                        go_on();
                        Ok(())
                    }
                    // Refused because something moved: show it as it is now.
                    Err(e) => {
                        on_stale.call(());
                        Err(e)
                    }
                }
            });
        }
    };
    let leave = move |_| {
        let (api, seen, text) = (api.clone(), seen.clone(), note.peek().clone());
        action.run(async move {
            client::leave_review(&api, id, &LeaveReview { note: text, seen }).await?;
            go_on();
            Ok(())
        });
    };
    let (d1, d2, d3, d4) = (decide.clone(), decide.clone(), decide.clone(), decide);

    let place_name = [review.basics.category.as_str(), review.basics.city.as_str(), review.basics.state.as_str()]
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let plan = project_path(&item.project.id.to_string(), "plan");
    let (verb, given_word) = if stamp { ("Stamp", "stamped") } else { ("Approve", "approved") };
    let look = if given { given_word.to_string() } else { look_word(f.round) };

    rsx! {
        Page {
            title: format!("{} · {}", item.project.code, item.project.name),
            subtitle: [item.task.name.clone(), look, place_name].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
            status: rsx! { if let Some(p) = place { span { class: "muted", "{p} that need you" } } },
            commands: rsx! {
                Commands {
                    Button { icon: "review", onclick: move |_| { nav.push(DESK); }, "All reviews" }
                    Button { icon: "plan", onclick: move |_| { nav.push(plan.clone()); }, "Open the plan" }
                }
            },
            notices: rsx! {
                {action.error()}
                if changed {
                    Banner { tone: Tone::Warn, message: format!("Since this was {given_word}: {}.", f.changed.join("; ")) }
                }
                if !given && !item.waiting.is_empty() {
                    Banner { tone: Tone::Info, message: format!("Not finished yet. It waits for: {}.", item.waiting.join(", ")) }
                }
            },
            div { class: "review-sheet",
                Pod { title: "What has changed",
                    if let Some(e) = item.asked.as_ref().filter(|_| f.round > 0) {
                        p { class: "review-asked",
                            b { "Sent back {local_date(e.at, offset)}" }
                            if let Some(by) = e.by { " by " PersonName { id: by } }
                            ": {e.says}"
                        }
                    }
                    match review.looked_at {
                        None => rsx! { p { class: "muted", "This is your first look, so there is nothing to compare with." } },
                        Some(at) if review.since.is_empty() => rsx! { p { class: "muted", "Nothing below has changed since your last decision or first look, {local_date(at, offset)}." } },
                        Some(at) => rsx! {
                            p { class: "muted", "Since your last decision or first look, {local_date(at, offset)}. These stay here until you decide." }
                            ul { class: "review-since",
                                for s in review.since.iter() { SinceRow { key: "{s.node}", since: s.clone() } }
                            }
                        },
                    }
                }
                Pod { title: "From the team",
                    if review.said.is_empty() {
                        p { class: "muted", "No note this time. Anyone on the job can leave one from the plan: open a step just before this one and pick \"Tell the reviewer\"." }
                    }
                    for (i, e) in review.said.iter().enumerate() {
                        p { key: "{i}", class: "review-said",
                            "“{e.says}” "
                            span { class: "muted", if let Some(by) = e.by { PersonName { id: by } } " · {local_date(e.at, offset)}" }
                        }
                    }
                }
                Pod { title: "What it rests on",
                    for n in f.needs.iter().chain(f.rests.iter()) {
                        p { key: "{n.label}", class: if n.met { "review-need met" } else { "review-need" },
                            if n.met { "✓ " } else { "○ " }
                            "{n.label}"
                            span { class: "muted", " · {n.says}" }
                        }
                    }
                    Pieces { project: item.project.id, pieces: review.pieces.clone() }
                }
                if !review.before.is_empty() {
                    Pod { title: "The work before it",
                        ul { class: "review-list",
                            for b in review.before.iter() {
                                li { key: "{b.task}",
                                    if b.done { "✓ " } else { "○ " }
                                    "{b.name}"
                                    if let Some(a) = b.assignee { span { class: "muted", " · " PersonName { id: a } } }
                                    if !b.unticked.is_empty() {
                                        div { class: "late-text", "Not ticked: {b.unticked.join(\"; \")}" }
                                    }
                                }
                            }
                        }
                    }
                }
                Pod { title: "Your note to yourself", note: "Only you see this.".to_string(),
                    EngineerInput { compact: true, multiline: true, text: note(), placeholder: "Checked the footings. Next: frost wall steel.",
                        on_text: move |t: String| note.set(t) }
                    Commands {
                        Button { busy: action.busy(), onclick: leave,
                            if next.is_some() { "Leave it for now and go to the next" } else { "Leave it for now" } }
                    }
                }
                Pod { title: "Decide",
                    p { class: "review-which",
                        if given && !changed {
                            "This is {given_word}, and nothing it rests on has changed."
                        } else {
                            "This decides " b { "{item.project.code} · {item.project.name}" } " and no other project."
                        }
                    }
                    if stamp && !mine {
                        p { class: "muted", "Only the person this stamp is assigned to can give it. It can be assigned to someone else on the plan." }
                    }
                    if review.can_work && !held {
                        Commands {
                            if !given && (!stamp || mine) {
                                if early {
                                    InputButton { label: format!("{verb} {code} early"), confirm_label: "Approve", placeholder: "Why before the work is finished".to_string(), busy: action.busy(),
                                        on_submit: move |why: String| d1(Decision::Approve, why) }
                                } else {
                                    Button { primary: true, busy: action.busy(), onclick: move |_| d2(Decision::Approve, String::new()), "{verb} {code}" }
                                }
                            }
                            if changed && (!stamp || mine) {
                                InputButton { label: "It makes no difference", confirm_label: "Save", placeholder: "Why it makes no difference".to_string(), busy: action.busy(),
                                    on_submit: move |why: String| d3(Decision::Accept, why) }
                            }
                            if !given || changed {
                                InputButton { label: "Send back", confirm_label: "Send back", placeholder: "What has to change".to_string(), busy: action.busy(),
                                    on_submit: move |why: String| d4(Decision::SendBack, why) }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn SinceRow(since: Since) -> Element {
    let (text, tone) = match since.what {
        SinceKind::Changed => ("changed", Tone::Warn),
        SinceKind::Added => ("new", Tone::Info),
        SinceKind::Removed => ("removed", Tone::Bad),
    };
    rsx! {
        li {
            b { "{since.title} " }
            Badge { text, tone }
            for (i, l) in since.lines.iter().enumerate() { div { key: "{i}", class: "muted", "{l}" } }
        }
    }
}

/// Most of a group shown before the rest is folded away.
const MOST_SHOWN: usize = 8;

#[component]
fn Pieces(project: NodeRef, pieces: Vec<Piece>) -> Element {
    if pieces.is_empty() {
        return rsx! { p { class: "muted", "This project has no calculations, files or building model in SES yet." } };
    }
    let mut groups: Vec<(String, Vec<Piece>)> = Vec::new();
    for p in pieces {
        match groups.iter_mut().find(|(g, _)| *g == p.group) {
            Some((_, list)) => list.push(p),
            None => groups.push((p.group.clone(), vec![p])),
        }
    }
    rsx! {
        for (group, list) in groups.iter() {
            div { key: "{group}",
                h3 { class: "review-group", "{group} ({list.len()})" }
                ul { class: "review-list",
                    for p in list.iter().take(MOST_SHOWN) { PieceRow { key: "{p.node}", project, piece: p.clone() } }
                }
                if list.len() > MOST_SHOWN {
                    details { class: "step-log",
                        summary { "{list.len() - MOST_SHOWN} more" }
                        ul { class: "review-list",
                            for p in list.iter().skip(MOST_SHOWN) { PieceRow { key: "{p.node}", project, piece: p.clone() } }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn PieceRow(project: NodeRef, piece: Piece) -> Element {
    let nav = navigator();
    let to = project_path(&project.to_string(), &piece.open);
    rsx! {
        li {
            button { class: "link", r#type: "button", onclick: move |_| { nav.push(to.clone()); }, "{piece.title}" }
            if !piece.says.is_empty() {
                span { class: if piece.worry { "late-text" } else { "muted" }, " · {piece.says}" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_one_wraps_and_never_is_the_same() {
        let n = |i| NodeRef::new(5, i);
        let q = [n(1), n(2), n(3)];
        assert_eq!(next_after(&q, n(1)), Some(n(2)));
        assert_eq!(next_after(&q, n(3)), Some(n(1)));
        // Opened from the plan, not in the queue: start at the top.
        assert_eq!(next_after(&q, n(9)), Some(n(1)));
        assert_eq!(next_after(&q[..1], n(1)), None);
        assert_eq!(next_after(&[], n(1)), None);
    }
}
