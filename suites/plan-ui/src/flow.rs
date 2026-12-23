//! What a workflow step says, as sentences to pick from and as a picture;
//! and how a step stands on a job (ADR 0133).

use std::collections::BTreeMap;

use dioxus::prelude::*;
use ses_ports::fmt::local_date;
use ses_ports::NodeRef;
use ses_ui::{
    Action, Badge, Banner, Button, Choice, Commands, EmptyState, EngineerInput, InputButton, Pod, Tone,
    person_name, show, use_api, use_directory, use_get, use_principal,
};
use suite_plan::client;
use suite_plan::dto::{
    Catalog, ChangeKind, Decide, Decision, Lead, Offer, Passed, PlanDto, PlanTaskDto, RunUpdate,
    SetLead, StepChange, TakeOffer, TakeRunUpdate, TemplateBody, TemplateTask, department_rank,
};
use suite_plan::flow::{Clause, Fact, Gate, Mode, Moment, Need, StepRule, Test, Then, sentence};

use crate::timer::local_offset_minutes;
use crate::widgets::{PersonPicker, dept_class};

// --- editing a step ----------------------------------------------------------

/// The choice a step holds that no suite here offers.
fn not_here(id: &str) -> Choice {
    Choice::new(id, format!("{id} (not available here)"))
}

/// Pick a signal, and what it is narrowed to.
#[component]
fn NeedPicker(
    need: Need,
    catalog: Catalog,
    #[props(default)] items_only: bool,
    disabled: bool,
    on_change: EventHandler<Need>,
) -> Element {
    let known = catalog.signals.iter().any(|s| s.id == need.signal);
    let hint = catalog
        .signals
        .iter()
        .find(|s| s.id == need.signal)
        .map(|s| s.detail.clone())
        .unwrap_or_default();
    let (n1, n2) = (need.clone(), need.clone());
    let mut choices: Vec<Choice> = catalog
        .signals
        .iter()
        .filter(|s| s.items || !items_only)
        .map(|s| Choice::new(&s.id, format!("{}: {}", s.suite, s.label)))
        .collect();
    if !known {
        choices.push(not_here(&need.signal));
    }
    rsx! {
        EngineerInput { compact: true, choice: need.signal.clone(), choices, disabled,
            on_choice: move |signal: String| on_change.call(Need { signal, ..n1.clone() }) }
        if !hint.is_empty() || !need.detail.is_empty() {
            EngineerInput { compact: true, text: need.detail.clone(), placeholder: "{hint}… (optional)", disabled, live: false,
                on_text: move |t: String| on_change.call(Need { detail: t.trim().to_string(), ..n2.clone() }) }
        }
    }
}

/// One line of the step's sentence: a lead word, then what follows it.
#[component]
fn Line(word: String, children: Element) -> Element {
    rsx! {
        div { class: "rule-line",
            span { class: "rule-word", "{word}" }
            div { class: "rule-parts", {children} }
        }
    }
}

/// Everything a step says beyond its name and dates. Reads as a sentence at
/// the top; each line below fills in one part of it.
#[component]
pub(crate) fn RuleEditor(
    body: TemplateBody,
    task: TemplateTask,
    catalog: Catalog,
    can_edit: bool,
    on_rule: EventHandler<StepRule>,
) -> Element {
    let rule = task.rule.0.clone();
    let off = !can_edit;
    // Change one part of the rule and hand the whole back.
    let set = {
        let rule = rule.clone();
        move |f: &dyn Fn(&mut StepRule)| {
            let mut r = rule.clone();
            f(&mut r);
            on_rule.call(r);
        }
    };
    let set = std::rc::Rc::new(set);
    let first = catalog.signals.first().map(|s| s.id.clone());
    let first_item = catalog.signals.iter().find(|s| s.items).map(|s| s.id.clone());
    let says = sentence(&body, &task, &catalog.signals);
    let gate_id = match &rule.gate {
        None => "none",
        Some(g) if g.stamp => "stamp",
        Some(_) => "approval",
    };
    let earlier: Vec<Choice> = std::iter::once(Choice::new("", "the steps just before it"))
        .chain(body.tasks.iter().filter(|t| t.key != task.key).map(|t| Choice::new(&t.key, &t.name)))
        .collect();

    rsx! {
        div { class: "rule-editor",
            p { class: "rule-sentence", "{says}" }
            Line { word: "If",
                if rule.when.is_empty() { span { class: "muted", "always" } }
                for (i, c) in rule.when.iter().enumerate() {
                    {
                        let (s1, s2, s3, s4) = (set.clone(), set.clone(), set.clone(), set.clone());
                        rsx! {
                            span { key: "{i}", class: "rule-item",
                                EngineerInput { compact: true, disabled: off, choice: c.fact.label(),
                                    choices: Fact::ALL.iter().map(|f| Choice::plain(f.label())).collect::<Vec<_>>(),
                                    on_choice: move |v: String| if let Some(f) = Fact::ALL.iter().find(|f| f.label() == v) { s1(&|r| r.when[i].fact = *f) } }
                                EngineerInput { compact: true, disabled: off, choice: c.test.label(),
                                    choices: Test::ALL.iter().map(|t| Choice::plain(t.label())).collect::<Vec<_>>(),
                                    on_choice: move |v: String| if let Some(t) = Test::ALL.iter().find(|t| t.label() == v) { s2(&|r| r.when[i].test = *t) } }
                                EngineerInput { compact: true, text: c.value.clone(), placeholder: "ICF", disabled: off, live: false,
                                    on_text: move |v: String| s3(&|r| r.when[i].value = v.trim().to_string()) }
                                if can_edit { button { class: "chip-x", title: "Remove", onclick: move |_| s4(&|r| { r.when.remove(i); }), "×" } }
                            }
                        }
                    }
                }
                if can_edit {
                    Button { small: true, onclick: { let s = set.clone(); move |_| s(&|r| r.when.push(Clause::default())) }, "+ condition" }
                }
            }
            Line { word: "Comes up",
                EngineerInput { compact: true, disabled: off, choice: rule.mode.label(),
                    choices: Mode::ALL.iter().map(|m| Choice::plain(m.label())).collect::<Vec<_>>(),
                    on_choice: { let s = set.clone(); move |v: String| if let Some(m) = Mode::ALL.iter().find(|m| m.label() == v) { s(&|r| r.mode = *m) } } }
                if let Some(n) = rule.repeat.clone() {
                    {
                        let (s1, s2) = (set.clone(), set.clone());
                        rsx! {
                            span { class: "rule-item",
                                "once for each of"
                                NeedPicker { need: n, catalog: catalog.clone(), items_only: true, disabled: off, on_change: move |n: Need| s1(&|r| r.repeat = Some(n.clone())) }
                                if can_edit { button { class: "chip-x", title: "Remove", onclick: move |_| s2(&|r| r.repeat = None), "×" } }
                            }
                        }
                    }
                } else if can_edit && rule.mode != Mode::Optional && let Some(sig) = first_item {
                    Button { small: true,
                        onclick: { let s = set.clone(); move |_| { let sig = sig.clone(); s(&|r| r.repeat = Some(Need::new(sig.clone(), ""))) } }, "+ repeat for each…" }
                }
            }
            Line { word: "Done when",
                if rule.done_when.is_empty() { span { class: "muted", "its person says so" } }
                for (i, n) in rule.done_when.iter().enumerate() {
                    {
                        let (s1, s2) = (set.clone(), set.clone());
                        rsx! {
                            span { key: "{i}", class: "rule-item",
                                NeedPicker { need: n.clone(), catalog: catalog.clone(), disabled: off, on_change: move |n: Need| s1(&|r| r.done_when[i] = n.clone()) }
                                if can_edit { button { class: "chip-x", title: "Remove", onclick: move |_| s2(&|r| { r.done_when.remove(i); }), "×" } }
                            }
                        }
                    }
                }
                if can_edit && let Some(sig) = first {
                    Button { small: true, onclick: { let s = set.clone(); move |_| { let sig = sig.clone(); s(&|r| r.done_when.push(Need::new(sig.clone(), ""))) } }, "+ proof" }
                }
            }
            Line { word: "Approval",
                EngineerInput { compact: true, disabled: off, choice: gate_id,
                    choices: vec![
                        Choice::new("none", "not an approval"),
                        Choice::new("approval", "approval stop: later steps wait for it"),
                        Choice::new("stamp", "engineer's stamp: cannot be overridden"),
                    ],
                    on_choice: {
                        let s = set.clone();
                        move |v: String| {
                            s(&|r| {
                                let back_to = r.gate.as_ref().map(|g| g.back_to.clone()).unwrap_or_default();
                                r.gate = match v.as_str() {
                                    "approval" => Some(Gate { stamp: false, back_to }),
                                    "stamp" => Some(Gate { stamp: true, back_to }),
                                    _ => None,
                                };
                            })
                        }
                    }
                }
                if let Some(g) = &rule.gate {
                    span { class: "rule-item",
                        "if sent back, reopen from"
                        EngineerInput { compact: true, disabled: off, choice: g.back_to.clone(), choices: earlier.clone(),
                            on_choice: { let s = set.clone(); move |v: String| s(&|r| if let Some(g) = &mut r.gate { g.back_to = v.clone() }) } }
                    }
                }
            }
            Line { word: "Then",
                if rule.then.is_empty() { span { class: "muted", "nothing happens by itself" } }
                for (i, t) in rule.then.iter().enumerate() {
                    {
                        let (s1, s2, s3) = (set.clone(), set.clone(), set.clone());
                        let mut asks: Vec<Choice> = catalog.requests.iter().map(|r| Choice::new(&r.id, &r.label)).collect();
                        if !asks.iter().any(|c| c.id == t.ask) { asks.push(not_here(&t.ask)); }
                        rsx! {
                            span { key: "{i}", class: "rule-item",
                                EngineerInput { compact: true, disabled: off, choice: t.at.id(),
                                    choices: Moment::ALL.iter().map(|m| Choice::new(m.id(), m.label())).collect::<Vec<_>>(),
                                    on_choice: move |v: String| if let Some(m) = Moment::ALL.iter().find(|m| m.id() == v) { s1(&|r| r.then[i].at = *m) } }
                                EngineerInput { compact: true, disabled: off, choice: t.ask.clone(), choices: asks,
                                    on_choice: move |v: String| s2(&|r| r.then[i].ask = v.clone()) }
                                if can_edit { button { class: "chip-x", title: "Remove", onclick: move |_| s3(&|r| { r.then.remove(i); }), "×" } }
                            }
                        }
                    }
                }
                if can_edit {
                    Button { small: true, onclick: { let s = set.clone(); move |_| s(&|r| r.then.push(Then { at: Moment::Ready, ask: suite_plan::flow::asks::REMIND.into() })) }, "+ reaction" }
                }
            }
        }
    }
}

// --- the picture ---------------------------------------------------------------

const BOX_W: f64 = 170.0;
const BOX_H: f64 = 54.0;
const GAP_X: f64 = 56.0;
const GAP_Y: f64 = 18.0;

/// Column and row of each step: a step stands right of everything it waits
/// on. A circle (reported elsewhere) just stops moving to the right.
fn places(body: &TemplateBody) -> BTreeMap<String, (usize, usize)> {
    let mut col: BTreeMap<&str, usize> = body.tasks.iter().map(|t| (t.key.as_str(), 0)).collect();
    for _ in 0..body.tasks.len() {
        let mut moved = false;
        for t in &body.tasks {
            let at = t.depends_on.iter().filter_map(|d| col.get(d.as_str())).map(|c| c + 1).max().unwrap_or(0);
            if at > col[t.key.as_str()] && at < body.tasks.len() {
                col.insert(&t.key, at);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let mut rows: BTreeMap<usize, usize> = BTreeMap::new();
    body.tasks
        .iter()
        .map(|t| {
            let c = col[t.key.as_str()];
            let row = rows.entry(c).or_default();
            *row += 1;
            (t.key.clone(), (c, *row - 1))
        })
        .collect()
}

/// The workflow as boxes and arrows. Pick a step, then "Connect" and pick
/// the step that should wait for it; picking a connected one lets go.
#[component]
pub(crate) fn FlowPicture(body: TemplateBody, can_edit: bool, open: Signal<Option<String>>, on_wait: EventHandler<(String, String)>) -> Element {
    let mut open = open;
    let mut linking = use_signal(|| false);
    if body.tasks.is_empty() {
        return rsx! {};
    }
    let at = places(&body);
    let xy = |k: &str| {
        let (c, r) = at[k];
        (c as f64 * (BOX_W + GAP_X) + 8.0, r as f64 * (BOX_H + GAP_Y) + 8.0)
    };
    let wide = at.values().map(|p| p.0).max().unwrap_or(0) as f64 * (BOX_W + GAP_X) + BOX_W + 16.0;
    let high = at.values().map(|p| p.1).max().unwrap_or(0) as f64 * (BOX_H + GAP_Y) + BOX_H + 16.0;
    let picked = open();
    let from = picked.as_ref().and_then(|k| body.tasks.iter().find(|t| t.key == *k)).map(|t| t.name.clone());
    let mut lines: Vec<(String, String, bool)> = Vec::new();
    for t in &body.tasks {
        let (x2, y2) = xy(&t.key);
        let y2 = y2 + BOX_H / 2.0;
        for d in t.depends_on.iter().filter(|d| at.contains_key(*d)) {
            let (x1, y1) = xy(d);
            let (x1, y1) = (x1 + BOX_W, y1 + BOX_H / 2.0);
            let bend = ((x2 - x1) / 2.0).max(20.0);
            let near = picked.as_ref().is_some_and(|k| k == d || *k == t.key);
            lines.push((format!("{d}>{}", t.key), format!("M{x1} {y1} C{} {y1} {} {y2} {x2} {y2}", x1 + bend, x2 - bend), near));
        }
    }
    rsx! {
        Pod { title: "Flow",
            note: "Each step stands to the right of what it waits on. Click a step to open it below.".to_string(),
            if can_edit {
                Commands {
                    if let Some(name) = &from {
                        if linking() {
                            span { class: "muted", "Click the step that should wait for \"{name}\", or one that waits already to let it go." }
                            Button { small: true, onclick: move |_| linking.set(false), "Cancel" }
                        } else {
                            Button { small: true, onclick: move |_| linking.set(true), "Connect \"{name}\" to…" }
                        }
                    }
                }
            }
            div { class: "flow-scroll",
                div { class: "flow-canvas", style: "width:{wide}px;height:{high}px",
                    svg { width: "{wide}", height: "{high}", view_box: "0 0 {wide} {high}",
                        defs {
                            marker { id: "flow-arrow", view_box: "0 0 8 8", ref_x: "7", ref_y: "4", marker_width: "7", marker_height: "7", orient: "auto",
                                path { d: "M0 0 L8 4 L0 8 z", class: "flow-head" }
                            }
                        }
                        for (id, d, near) in lines.iter() {
                            path { key: "{id}", d: "{d}", class: if *near { "flow-line near" } else { "flow-line" }, marker_end: "url(#flow-arrow)" }
                        }
                    }
                    for t in body.tasks.iter() {
                        {
                            let (x, y) = xy(&t.key);
                            let key = t.key.clone();
                            let picked = picked.clone();
                            let mut class = format!("flow-step {}", dept_class(&t.department));
                            if picked.as_deref() == Some(t.key.as_str()) { class.push_str(" picked"); }
                            if !t.rule.laid_out() || !t.rule.when.is_empty() { class.push_str(" maybe"); }
                            let marks = marks(&t.rule);
                            rsx! {
                                button { key: "{t.key}", class: "{class}", style: "left:{x}px;top:{y}px;width:{BOX_W}px;height:{BOX_H}px", title: "{t.name}",
                                    onclick: move |_| {
                                        match (&picked, linking()) {
                                            (Some(from), true) if *from != key => {
                                                on_wait.call((from.clone(), key.clone()));
                                                linking.set(false);
                                            }
                                            _ => open.set(Some(key.clone())),
                                        }
                                    },
                                    span { class: "flow-name", "{t.name}" }
                                    span { class: "flow-marks", "{marks}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// What a step does beyond waiting, in a few words.
fn marks(r: &StepRule) -> String {
    let mut out: Vec<&str> = Vec::new();
    match &r.gate {
        Some(g) if g.stamp => out.push("stamp"),
        Some(_) => out.push("approval"),
        None => {}
    }
    if !r.when.is_empty() {
        out.push("if…");
    }
    if r.repeat.is_some() {
        out.push("for each");
    }
    match r.mode {
        Mode::Optional => out.push("when added"),
        Mode::Anytime => out.push("any time"),
        Mode::InOrder => {}
    }
    if !r.done_when.is_empty() {
        out.push("proof");
    }
    if !r.then.is_empty() {
        out.push("reacts");
    }
    out.join(" · ")
}

// --- a step on a job --------------------------------------------------------------

/// A few words on a card's face; empty for a plain one.
pub(crate) fn face(t: &PlanTaskDto) -> Option<(String, Tone)> {
    let f = &t.flow;
    let (text, tone) = if f.retired {
        ("no longer in the workflow", Tone::Neutral)
    } else if !f.needed {
        ("not needed", Tone::Neutral)
    } else if !f.changed.is_empty() {
        ("changed since", Tone::Bad)
    } else if t.done() {
        return match f.passed {
            Passed::Overridden => Some(("overridden".into(), Tone::Warn)),
            Passed::Approved => Some(("approved".into(), Tone::Ok)),
            Passed::No => None,
        };
    } else if !f.held_by.is_empty() {
        ("waits for approval", Tone::Warn)
    } else if let Some(g) = &f.rule.gate {
        match (g.stamp, f.ready) {
            (true, true) => ("ready to stamp", Tone::Info),
            (false, true) => ("ready to approve", Tone::Info),
            (true, false) => ("stamp", Tone::Neutral),
            (false, false) => ("approval stop", Tone::Neutral),
        }
    } else if f.proven {
        ("proof is ready", Tone::Ok)
    } else {
        return None;
    };
    Some((text.into(), tone))
}

#[component]
pub(crate) fn FlowFace(task: PlanTaskDto) -> Element {
    match face(&task) {
        Some((text, tone)) => rsx! { div { class: "card-meta", Badge { text, tone } } },
        None => rsx! {},
    }
}

/// How a step stands, and what may be decided about it.
#[component]
pub(crate) fn StepPanel(plan: PlanDto, task: PlanTaskDto, action: Action, on_plan: EventHandler<PlanDto>) -> Element {
    let api = use_api();
    let me = use_principal();
    let directory = use_directory();
    let f = task.flow.clone();
    let id = task.id;
    // Anyone on the job can point the reviewer at something, from the
    // approval or from a step just before it.
    let waits = |t: &PlanTaskDto| t.flow.needed && t.flow.rule.gate.is_some() && t.flow.passed == Passed::No;
    let tells = plan.access.work && (waits(&task) || plan.tasks.iter().any(|t| t.depends_on.contains(&id) && waits(t)));
    if f == Default::default() && !tells {
        return rsx! {};
    }
    let nav = navigator();
    let tell = {
        let api = api.clone();
        move |says: String| {
            let api = api.clone();
            action.run(async move {
                on_plan.call(client::tell_reviewer(&api, id, says).await?);
                Ok(())
            });
        }
    };
    let revision = task.revision;
    let work = plan.access.work;
    let name = |n: &NodeRef| plan.task(*n).map(|t| t.name.clone()).unwrap_or_else(|| "a step".into());
    let decide = move |decision: Decision, reason: String| {
        let api = api.clone();
        action.run(async move {
            on_plan.call(client::decide(&api, id, revision, &Decide { decision, reason, seen: None }).await?);
            Ok(())
        });
    };
    let (d1, d2, d3, d4, d5) = (decide.clone(), decide.clone(), decide.clone(), decide.clone(), decide);
    let gate = f.rule.gate.clone().filter(|_| f.needed);
    let stamp = gate.as_ref().is_some_and(|g| g.stamp);
    let held = !f.held_by.is_empty();
    let early = !f.ready || f.needs.iter().any(|n| !n.met);
    let mine = task.assignee == Some(me.person);
    let offset = local_offset_minutes();
    let holds: Vec<String> = f.held_by.iter().map(name).collect();

    rsx! {
        div { class: "step-panel",
            if f.retired { Banner { tone: Tone::Info, message: "The workflow no longer has this step. It stays because work was done on it." } }
            if !f.needed { Banner { tone: Tone::Info, message: format!("Not needed on this job: it applies if {}.", f.rule.when.iter().map(|c| c.words()).collect::<Vec<_>>().join(" and ")) } }
            if held { Banner { tone: Tone::Warn, message: format!("Waits for approval: {}.", holds.join(", ")) } }
            if !f.needs.is_empty() {
                div { class: "step-needs",
                    span { class: "rule-word", "Done when" }
                    ul {
                        for (i, n) in f.needs.iter().enumerate() {
                            li { key: "{i}", class: if n.met { "met" } else { "" },
                                if n.met { "✓ " } else { "○ " }
                                "{n.label}"
                                span { class: "muted", " · {n.says}" }
                            }
                        }
                    }
                }
            }
            if f.proven && !task.done() && gate.is_none() {
                Banner { tone: Tone::Ok, message: "Its proof is ready. Mark it done when you agree." }
            }
            if !f.changed.is_empty() {
                Banner { tone: Tone::Warn, message: format!("Since this was finished: {}. Reopen it, or say why it makes no difference.", f.changed.join("; ")) }
                if work && (!stamp || mine) {
                    InputButton { label: "No difference", confirm_label: "Save", placeholder: "Why it makes no difference".to_string(), small: true, busy: action.busy(),
                        on_submit: move |why: String| d1(Decision::Accept, why) }
                }
            }
            if gate.is_some() && f.passed == Passed::No && work && !held {
                Commands {
                    if stamp && !mine {
                        span { class: "muted", "Only the person this stamp is assigned to can give it. Assign it below." }
                    } else if early {
                        InputButton { label: if stamp { "Stamp early" } else { "Approve early" }, confirm_label: "Approve", placeholder: "Why before the work is finished".to_string(), busy: action.busy(),
                            on_submit: move |why: String| d2(Decision::Approve, why) }
                    } else {
                        Button { primary: true, busy: action.busy(), onclick: move |_| d3(Decision::Approve, String::new()), if stamp { "Stamp" } else { "Approve" } }
                    }
                    InputButton { label: "Send back", confirm_label: "Send back", placeholder: "What has to change".to_string(), busy: action.busy(),
                        on_submit: move |why: String| d4(Decision::SendBack, why) }
                    if !stamp {
                        InputButton { label: "Go on without it", confirm_label: "Override", placeholder: "Why the work goes on".to_string(), danger: true, busy: action.busy(),
                            on_submit: move |why: String| d5(Decision::Override, why) }
                    }
                }
            }
            if tells || gate.is_some() {
                Commands {
                    if gate.is_some() {
                        Button { small: true, onclick: move |_| { nav.push(crate::review::review_path(id)); }, "Open the review" }
                    }
                    if tells {
                        InputButton { label: "Tell the reviewer", confirm_label: "Send", placeholder: "What are you least sure about?".to_string(), small: true, busy: action.busy(),
                            on_submit: tell }
                    }
                }
            }
            if !f.log.is_empty() {
                details { class: "step-log",
                    summary { "History ({f.log.len()})", if f.round > 0 { " · sent back {f.round}×" } }
                    ul {
                        for (i, e) in f.log.iter().enumerate() {
                            li { key: "{i}",
                                span { class: "muted", "{local_date(e.at, offset)} " }
                                b { "{event_word(&e.kind)}" }
                                if let Some(w) = &e.whom { " to {person_name(&directory, w)}" }
                                if let Some(by) = &e.by { span { class: "muted", " by {person_name(&directory, by)}" } }
                                if !e.says.is_empty() { ": {e.says}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn event_word(kind: &str) -> &str {
    match kind {
        "approved" => "Approved",
        "overridden" => "Overridden",
        "sent_back" => "Sent back",
        "reassigned" => "Reassigned",
        "reopened" => "Reopened",
        "accepted" => "Change accepted",
        "finished" => "Finished",
        "reminder" => "Reminder",
        "asked" => "By the workflow",
        "refused" => "Could not be done",
        "told" => "Note for the reviewer",
        other => other,
    }
}

// --- the plan's workflows ------------------------------------------------------------

fn kind_word(k: ChangeKind) -> &'static str {
    match k {
        ChangeKind::Added => "New",
        ChangeKind::AddedPast => "New, but the job is past it",
        ChangeKind::Changed => "Changed",
        ChangeKind::Removed => "Removed",
        ChangeKind::Retired => "Kept, no longer in the workflow",
        ChangeKind::Finished => "Finished, stays as it is",
    }
}

/// A comparison, step by step. `extra` adds a control to a row.
#[component]
pub(crate) fn Changes(list: Vec<StepChange>, #[props(default)] picked: Option<Signal<Vec<String>>>) -> Element {
    if list.is_empty() {
        return rsx! { EmptyState { message: "No step changes." } };
    }
    rsx! {
        table { class: "flow-changes",
            tbody {
                for c in list.iter() {
                    tr { key: "{c.step}-{c.name}",
                        td { "{c.name}" }
                        td { class: "nowrap", "{kind_word(c.what)}" }
                        td { class: "muted", "{c.says.join(\"; \")}" }
                        td {
                            if c.what == ChangeKind::AddedPast && let Some(mut picked) = picked {
                                {
                                    let step = c.step.clone();
                                    rsx! {
                                        label { class: "inline-check",
                                            input { r#type: "checkbox", checked: picked().contains(&step),
                                                onchange: move |e: FormEvent| {
                                                    let step = step.clone();
                                                    picked.with_mut(|p| if e.checked() { p.push(step) } else { p.retain(|s| *s != step) })
                                                } }
                                            "Add it anyway"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The comparison with a run's newest version, and taking it.
#[component]
pub(crate) fn RunUpdatePod(plan: PlanDto, run: u32, action: Action, on_plan: EventHandler<PlanDto>, on_close: EventHandler<()>) -> Element {
    let api = use_api();
    let pid = plan.project.id;
    let revision = plan.revision;
    let update = use_get::<RunUpdate>(move || client::run_update(pid, run));
    let picked = use_signal(Vec::<String>::new);
    rsx! {
        {show(update, move |u| {
            let (api, to) = (api.clone(), u.to);
            rsx! {
                Pod { title: format!("Move \"{}\" from version {} to {}", u.name, u.from, u.to),
                    note: "Finished steps stay as they are, and what you changed on this job is kept.".to_string(),
                    Changes { list: u.changes.clone(), picked: Some(picked) }
                    Commands {
                        Button { primary: true, busy: action.busy(),
                            onclick: move |_| {
                                let api = api.clone();
                                action.run(async move {
                                    let body = TakeRunUpdate { to, add_past: picked() };
                                    on_plan.call(client::take_run_update(&api, pid, revision, run, &body).await?);
                                    on_close.call(());
                                    Ok(())
                                });
                            },
                            "Move this job"
                        }
                        Button { onclick: move |_| on_close.call(()), "Not now" }
                    }
                }
            }
        })}
    }
}

/// Steps waiting to be added.
#[component]
pub(crate) fn Offers(plan: PlanDto, action: Action, on_plan: EventHandler<PlanDto>) -> Element {
    let api = use_api();
    if plan.offers.is_empty() || !plan.access.work {
        return rsx! {};
    }
    let pid = plan.project.id;
    let take = move |o: Offer| {
        let api = api.clone();
        action.run(async move {
            on_plan.call(client::take_offer(&api, pid, &TakeOffer { run: o.run, step: o.step, each: o.each }).await?);
            Ok(())
        });
    };
    rsx! {
        div { class: "chips flow-offers",
            span { class: "muted", "Add from the workflow:" }
            for (i, o) in plan.offers.iter().enumerate() {
                {
                    let (o2, take) = (o.clone(), take.clone());
                    rsx! { button { key: "{i}", class: "chip", disabled: action.busy(), onclick: move |_| take(o2.clone()), "+ {o.name}" } }
                }
            }
        }
    }
}

/// Who leads each department on this job.
#[component]
pub(crate) fn LeadsPod(plan: PlanDto, action: Action, on_plan: EventHandler<PlanDto>, on_close: EventHandler<()>) -> Element {
    let api = use_api();
    let pid = plan.project.id;
    let mut departments: Vec<String> = plan
        .tasks
        .iter()
        .map(|t| t.department.clone())
        .chain(plan.leads.iter().map(|l: &Lead| l.department.clone()))
        .filter(|d| !d.is_empty())
        .collect();
    departments.sort_by_key(|d| (department_rank(d), d.clone()));
    departments.dedup();
    rsx! {
        Pod { title: "Department leads",
            note: "New cards go to the lead, and a workflow can hand them a step when it is ready. Cards that have someone keep them.".to_string(),
            commands: rsx! { Commands { Button { small: true, onclick: move |_| on_close.call(()), "Close" } } },
            table { tbody {
                for d in departments.iter() {
                    {
                        let lead = plan.leads.iter().find(|l| ses_ports::same_work(&l.department, d)).map(|l| l.person);
                        let (api, d2) = (api.clone(), d.clone());
                        rsx! {
                            tr { key: "{d}",
                                td { crate::widgets::DeptPill { name: d.clone() } }
                                td { PersonPicker { value: lead, department: d.clone(), none_label: "No lead",
                                    on_pick: move |person| {
                                        let (api, department) = (api.clone(), d2.clone());
                                        action.run(async move {
                                            on_plan.call(client::set_lead(&api, pid, &SetLead { department, person }).await?);
                                            Ok(())
                                        });
                                    } } }
                            }
                        }
                    }
                }
            } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_stands_right_of_what_it_waits_on() {
        let step = |k: &str, on: &[&str]| TemplateTask {
            key: k.into(),
            depends_on: on.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let body = TemplateBody {
            tasks: vec![step("c", &["a", "b"]), step("a", &[]), step("b", &["a"]), step("d", &["a"])],
            ..Default::default()
        };
        let at = places(&body);
        assert_eq!((at["a"], at["b"], at["d"], at["c"]), ((0, 0), (1, 0), (1, 1), (2, 0)));
        // A circle still draws.
        let round = TemplateBody { tasks: vec![step("x", &["y"]), step("y", &["x"])], ..Default::default() };
        assert_eq!(places(&round).len(), 2);
    }
}
