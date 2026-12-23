//! What a person works on next, from the tasks alone (ADR 0135): which step
//! of a card its timer is for, how long a stretch suits it, and which card
//! to offer first. Pure, so the sidebar, the board and My work all agree.

use ses_ports::WorkTag;
use ses_ports::focus::WorkFacts;

use crate::dto::{CheckItem, MyWorkItem, PlanTaskDto, Stage};

/// The first step not ticked yet.
pub fn open_step(task: &PlanTaskDto) -> Option<&CheckItem> {
    task.checklist.iter().find(|s| !s.done)
}

/// What starting `task` from outside its panel records time against: its
/// next open step, or the card as a whole when it has none.
pub fn tag(task: &PlanTaskDto) -> WorkTag {
    match open_step(task) {
        Some(s) => WorkTag {
            item: s.key.clone(),
            item_label: s.text.clone(),
            rate_class: if s.rate_class.is_empty() {
                task.rate_class.clone()
            } else {
                s.rate_class.clone()
            },
        },
        None => WorkTag {
            rate_class: task.rate_class.clone(),
            ..Default::default()
        },
    }
}

/// What the plan knows about a step (empty key: the whole card). A step's
/// estimate is an even share of its card's; steps have none of their own.
pub fn facts(task: &PlanTaskDto, step: &str) -> WorkFacts {
    let card = task.hours * 60;
    if step.is_empty() {
        return WorkFacts {
            estimate_minutes: card,
            logged_minutes: task.time.minutes,
        };
    }
    WorkFacts {
        estimate_minutes: card / task.checklist.len().max(1) as u32,
        logged_minutes: task.time.step(step).map(|s| s.minutes).unwrap_or(0),
    }
}

/// Whether its person could work on it now: nothing before it is open, no
/// approval holds it, and it is not itself an approval or already in review.
pub fn can_start(task: &PlanTaskDto) -> bool {
    matches!(task.stage, Stage::Todo | Stage::Doing)
        && task.waiting_on.is_empty()
        && task.flow.needed
        && !task.flow.retired
        && task.flow.held_by.is_empty()
        && task.flow.rule.gate.is_none()
}

/// The card to offer: past due first, then what is already begun, then the
/// soonest due. `items` are in My work's order (soonest due first), which
/// breaks ties.
pub fn pick(items: &[MyWorkItem]) -> Option<&MyWorkItem> {
    items.iter().filter(|m| can_start(&m.task)).min_by_key(|m| {
        let begun = m.task.stage == Stage::Doing || m.task.time.minutes > 0;
        (!m.task.late, !begun, m.task.due.is_none())
    })
}
