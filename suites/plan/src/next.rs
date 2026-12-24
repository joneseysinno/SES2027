//! What a person works on next, from the tasks alone (ADR 0139): which step
//! of a card its timer is for, how long a stretch suits it, and which card
//! to offer first. Pure, so the sidebar, the board and My work all agree.

use ses_ports::{NodeRef, WorkTag};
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

/// The project page a person has in front of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub project: NodeRef,
    /// The page's address; it names the record when one is open.
    pub path: String,
    /// When they came to it (ms since epoch).
    pub at: i64,
}

/// What says which task a person is on, besides the tasks themselves. All of
/// it is their own use of SES: nothing outside it is looked at (ADR 0161).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Signs {
    pub place: Option<Place>,
    /// The task their timer last stopped on, and when.
    pub stopped: Option<(NodeRef, i64)>,
    /// Tasks with time of theirs today.
    pub today: Vec<NodeRef>,
}

/// A task they may be on, and the reason, in words for the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Guess {
    pub item: MyWorkItem,
    pub why: String,
}

/// What the person is probably working on, likeliest first: the task about
/// the record they have open; then whichever is newer, the project they have
/// open or the task they last left; then today's work; then what [`pick`]
/// would offer. Only tasks that can start.
pub fn guesses(items: &[MyWorkItem], signs: &Signs) -> Vec<Guess> {
    let noted = items.iter().filter_map(|m| m.left_off.at.map(|at| (m.task.id, at)));
    let last = noted.chain(signs.stopped).max_by_key(|(_, at)| *at);
    let place = signs.place.as_ref();
    let place_is_newer = place.is_some_and(|p| last.is_none_or(|(_, at)| p.at > at));

    let mut ranked: Vec<_> = items
        .iter()
        .filter(|m| can_start(&m.task))
        .map(|m| {
            let t = &m.task;
            let begun = t.stage == Stage::Doing || t.time.minutes > 0;
            let here = place.filter(|p| p.project == m.project.id);
            let open = here.and_then(|p| {
                t.about.iter().find(|a| a.node.is_some_and(|n| p.path.split(['/', '?', '=', '&']).any(|s| s == n.to_string())))
            });
            let on_page = format!("You have {} open", m.project.code);
            let (rank, why) = if let Some(a) = open {
                (0, format!("You have {} open", a.name))
            } else if here.is_some() && place_is_newer {
                (1, on_page)
            } else if last.is_some_and(|(id, _)| id == t.id) {
                (2, "You were on it last".to_string())
            } else if here.is_some() {
                (3, on_page)
            } else if signs.today.contains(&t.id) {
                (4, "You worked on it today".to_string())
            } else if t.late {
                (5, "Past due".to_string())
            } else if begun {
                (5, "Already begun".to_string())
            } else {
                (5, "Next on your list".to_string())
            };
            ((rank, t.assignee.is_none(), !t.late, !begun, t.due.is_none()), Guess { item: m.clone(), why })
        })
        .collect();
    // A stable sort: equals stay in My work's order.
    ranked.sort_by_key(|(key, _)| *key);
    ranked.into_iter().map(|(_, g)| g).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_ports::ProjectSummary;

    fn node(space: u16, n: u128) -> NodeRef {
        NodeRef::new(space, n)
    }

    fn item(project: u128, id: u128) -> MyWorkItem {
        let mut task: PlanTaskDto = serde_json::from_value(serde_json::json!({
            "id": node(5, id), "name": format!("Task {id}"), "description": "", "phase": "",
            "department": "", "assignee": node(1, 1), "stage": Stage::Todo, "start": null,
            "due": null, "hours": 4, "depends_on": [], "waiting_on": [], "checklist": [], "late": false,
        }))
        .unwrap();
        task.flow.needed = true;
        MyWorkItem {
            project: ProjectSummary {
                id: node(4, project),
                code: format!("P{project}"),
                name: String::new(),
                status: "active".into(),
            },
            phase: String::new(),
            task,
            left_off: Default::default(),
        }
    }

    fn at(project: u128, path: &str, at: i64) -> Option<Place> {
        Some(Place { project: node(4, project), path: path.into(), at })
    }

    fn told(items: &[MyWorkItem], signs: &Signs) -> Vec<(String, String)> {
        guesses(items, signs).into_iter().map(|g| (g.item.task.name, g.why)).collect()
    }

    fn first(items: &[MyWorkItem], signs: &Signs) -> (String, String) {
        told(items, signs).remove(0)
    }

    #[test]
    fn with_no_signs_it_is_the_card_the_sidebar_offers() {
        let mut items = vec![item(1, 1), item(1, 2), item(2, 3)];
        items[2].task.late = true;
        assert_eq!(first(&items, &Signs::default()), ("Task 3".into(), "Past due".into()));
        assert_eq!(pick(&items).unwrap().task.name, "Task 3");
        assert_eq!(told(&items, &Signs::default()).len(), 3, "the rest are there to choose from");
    }

    #[test]
    fn the_newer_of_the_open_project_and_the_last_task_wins() {
        let items = vec![item(1, 1), item(2, 2), item(2, 3)];
        let stopped = Some((node(5, 1), 100));
        let later = Signs { place: at(2, "/projects/x/plan", 200), stopped, today: vec![] };
        assert_eq!(first(&items, &later), ("Task 2".into(), "You have P2 open".into()));
        let earlier = Signs { place: at(2, "/projects/x/plan", 50), ..later };
        assert_eq!(first(&items, &earlier), ("Task 1".into(), "You were on it last".into()));
        // A note on where they left off says when they were on it too.
        let mut noted = items.clone();
        noted[2].left_off.at = Some(300);
        assert_eq!(first(&noted, &earlier).0, "Task 3");
    }

    #[test]
    fn the_open_record_beats_everything_on_the_project() {
        let calc = node(9, 77);
        let mut items = vec![item(1, 1), item(1, 2)];
        items[0].task.late = true;
        items[1].task.about = vec![crate::dto::AboutLink { key: "k".into(), name: "Beam B1".into(), node: Some(calc) }];
        let signs = Signs { place: at(1, &format!("/projects/x/analysis/{calc}"), 5), stopped: Some((node(5, 1), 9)), today: vec![] };
        assert_eq!(first(&items, &signs), ("Task 2".into(), "You have Beam B1 open".into()));
    }

    #[test]
    fn mine_come_before_nobodys_and_blocked_work_is_never_guessed() {
        let mut items = vec![item(1, 1), item(1, 2), item(1, 3)];
        items[0].task.assignee = None;
        items[2].task.waiting_on = vec![node(5, 1)];
        let signs = Signs { place: at(1, "/projects/x", 5), stopped: Some((node(5, 3), 9)), today: vec![] };
        let names: Vec<String> = told(&items, &signs).into_iter().map(|g| g.0).collect();
        assert_eq!(names, ["Task 2", "Task 1"]);
    }
}
