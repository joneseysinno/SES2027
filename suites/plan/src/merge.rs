//! Taking a newer version of a workflow into a copy that has gone its own
//! way: a job in progress, or a person's own version (ADR 0131).
//!
//! Three texts meet: the version both started from (`base`), the newer one
//! (`theirs`) and the copy (`mine`). What only they changed is taken; what I
//! changed is kept and said, so nothing is lost without a word.

use std::collections::{BTreeMap, BTreeSet};

use crate::dto::{ChangeKind, Phase, StepChange, TemplateBody, TemplateTask};
use crate::flow::Gate;

/// Is `name`d thing taken, kept, or untouched? Answers the value to use.
fn pick<T: PartialEq + Clone>(
    says: &mut Vec<String>,
    base: &T,
    theirs: &T,
    mine: &T,
    changed: impl FnOnce() -> String,
    what: &str,
) -> T {
    if theirs == base || theirs == mine {
        mine.clone()
    } else if mine == base {
        says.push(changed());
        theirs.clone()
    } else {
        says.push(format!("yours is kept: {what}"));
        mine.clone()
    }
}

fn is_stamp(g: &Option<Gate>) -> bool {
    g.as_ref().is_some_and(|g| g.stamp)
}

/// One step, and what became of each difference, in words.
pub fn merge_step(
    base: &TemplateTask,
    theirs: &TemplateTask,
    mine: &TemplateTask,
) -> (TemplateTask, Vec<String>) {
    let mut says = Vec::new();
    let s = &mut says;
    let mut out = mine.clone();
    out.name = pick(s, &base.name, &theirs.name, &mine.name, || format!("renamed to \"{}\"", theirs.name), "name");
    out.description =
        pick(s, &base.description, &theirs.description, &mine.description, || "new description".into(), "description");
    out.phase = pick(s, &base.phase, &theirs.phase, &mine.phase, || "moved to another phase".into(), "phase");
    out.department = pick(s, &base.department, &theirs.department, &mine.department,
        || format!("now {}", theirs.department), "department");
    out.offset = pick(s, &base.offset, &theirs.offset, &mine.offset,
        || format!("earliest start day {} to {}", base.offset, theirs.offset), "earliest start");
    out.days = pick(s, &base.days, &theirs.days, &mine.days,
        || format!("{} to {} days", base.days, theirs.days), "length");
    out.hours = pick(s, &base.hours, &theirs.hours, &mine.hours,
        || format!("estimate {} h to {} h", base.hours, theirs.hours), "estimate");
    out.depends_on = pick(s, &base.depends_on, &theirs.depends_on, &mine.depends_on,
        || "waits on different steps".into(), "what it waits on");
    out.rate_class =
        pick(s, &base.rate_class, &theirs.rate_class, &mine.rate_class, || "billed at another rate".into(), "rate");
    out.billable = pick(s, &base.billable, &theirs.billable, &mine.billable,
        || if theirs.billable { "now billable" } else { "no longer billable" }.into(), "billable");

    // Checklist lines are taken one by one, so a line added on the job stays.
    if theirs.checklist != base.checklist {
        let had: BTreeSet<&String> = base.checklist.iter().collect();
        let now: BTreeSet<&String> = theirs.checklist.iter().collect();
        let before = out.checklist.clone();
        out.checklist.retain(|l| now.contains(l) || !had.contains(l));
        for l in &theirs.checklist {
            if !had.contains(l) && !out.checklist.contains(l) {
                out.checklist.push(l.clone());
            }
        }
        if out.checklist != before {
            s.push("checklist updated".into());
        }
    }

    // Each part of the rule on its own: proof changed here and a condition
    // changed there do not fight.
    let (b, t, m) = (&base.rule, &theirs.rule, &mine.rule);
    let r = &mut out.rule;
    r.done_when = pick(s, &b.done_when, &t.done_when, &m.done_when, || "needs different proof".into(), "proof");
    r.when = pick(s, &b.when, &t.when, &m.when, || "different conditions".into(), "conditions");
    r.mode = pick(s, &b.mode, &t.mode, &m.mode, || t.mode.label().to_lowercase(), "when it comes up");
    r.repeat = pick(s, &b.repeat, &t.repeat, &m.repeat, || "repeats differently".into(), "repeat");
    r.then = pick(s, &b.then, &t.then, &m.then, || "different reactions".into(), "reactions");
    r.gate = if is_stamp(&m.gate) && !is_stamp(&t.gate) {
        if is_stamp(&b.gate) {
            s.push("the stamp stays: it cannot be dropped from work in progress".into());
        }
        m.gate.clone()
    } else {
        pick(s, &b.gate, &t.gate, &m.gate,
            || if t.gate.is_some() { "now an approval stop" } else { "no longer an approval stop" }.into(),
            "approval stop")
    };
    (out, says)
}

/// A template taking its source's newer version. Answers the new body and
/// what changed, step by step.
pub fn merge_body(
    base: &TemplateBody,
    theirs: &TemplateBody,
    mine: &TemplateBody,
) -> (TemplateBody, Vec<StepChange>) {
    let mut changes = Vec::new();
    let of = |b: &TemplateBody| -> BTreeMap<String, TemplateTask> {
        b.tasks.iter().map(|t| (t.key.clone(), t.clone())).collect()
    };
    let (b, t, m) = (of(base), of(theirs), of(mine));

    // Tasks in my order, then the new ones after the step they follow there.
    let mut tasks: Vec<TemplateTask> = Vec::new();
    for step in &mine.tasks {
        match (b.get(&step.key), t.get(&step.key)) {
            (Some(old), Some(new)) => {
                let (merged, says) = merge_step(old, new, step);
                if !says.is_empty() {
                    changes.push(change(&merged, ChangeKind::Changed, says));
                }
                tasks.push(merged);
            }
            (Some(old), None) if old == step => {
                changes.push(change(step, ChangeKind::Removed, Vec::new()));
            }
            (Some(_), None) => {
                changes.push(change(step, ChangeKind::Changed, vec![
                    "dropped there, but you changed it, so yours is kept".into(),
                ]));
                tasks.push(step.clone());
            }
            (None, _) => tasks.push(step.clone()),
        }
    }
    for (i, step) in theirs.tasks.iter().enumerate() {
        if b.contains_key(&step.key) || m.contains_key(&step.key) {
            continue;
        }
        let at = theirs.tasks[..i]
            .iter()
            .rev()
            .find_map(|p| tasks.iter().position(|x| x.key == p.key))
            .map_or(0, |i| i + 1);
        changes.push(change(step, ChangeKind::Added, Vec::new()));
        tasks.insert(at, step.clone());
    }
    let keys: BTreeSet<String> = tasks.iter().map(|t| t.key.clone()).collect();
    for step in &mut tasks {
        step.depends_on.retain(|d| keys.contains(d));
        if let Some(g) = &mut step.rule.gate
            && !keys.contains(&g.back_to)
        {
            g.back_to.clear();
        }
    }

    let mut phases: Vec<Phase> = mine.phases.clone();
    for p in &mut phases {
        let old = base.phases.iter().find(|x| x.key == p.key);
        let new = theirs.phases.iter().find(|x| x.key == p.key);
        if let (Some(old), Some(new)) = (old, new)
            && p.name == old.name
        {
            p.name = new.name.clone();
        }
    }
    for p in &theirs.phases {
        let known = |list: &[Phase]| list.iter().any(|x| x.key == p.key);
        if !known(&phases) && (!known(&base.phases) || tasks.iter().any(|t| t.phase == p.key)) {
            phases.push(p.clone());
        }
    }
    phases.retain(|p| {
        let dropped = base.phases.iter().any(|x| x.key == p.key)
            && !theirs.phases.iter().any(|x| x.key == p.key);
        !dropped || tasks.iter().any(|t| t.phase == p.key)
    });

    let mut quiet = Vec::new();
    let body = TemplateBody {
        name: mine.name.clone(),
        description: pick(&mut quiet, &base.description, &theirs.description, &mine.description, String::new, ""),
        category: pick(&mut quiet, &base.category, &theirs.category, &mine.category, String::new, ""),
        phases,
        tasks,
    };
    (body, changes)
}

pub(crate) fn change(step: &TemplateTask, what: ChangeKind, says: Vec<String>) -> StepChange {
    StepChange { step: step.key.clone(), name: step.name.clone(), what, says }
}

/// What a step waits on once steps that are not on the board are looked
/// through: waiting on an optional review means waiting on what the review
/// waits on, so an approval before it still holds.
pub fn waits_on(body: &TemplateBody, step: &TemplateTask, on_board: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut queue: std::collections::VecDeque<String> = step.depends_on.iter().cloned().collect();
    while let Some(k) = queue.pop_front() {
        if !seen.insert(k.clone()) {
            continue;
        }
        if on_board(&k) {
            out.push(k);
        } else if let Some(t) = body.tasks.iter().find(|t| t.key == k) {
            queue.extend(t.depends_on.iter().cloned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::{Need, StepRule};

    fn step(key: &str, hours: u32) -> TemplateTask {
        TemplateTask {
            key: key.into(),
            name: key.into(),
            phase: "p".into(),
            department: "Engineering".into(),
            hours,
            ..Default::default()
        }
    }
    fn body(tasks: Vec<TemplateTask>) -> TemplateBody {
        TemplateBody { name: "W".into(), phases: vec![Phase::new("p", "P")], tasks, ..Default::default() }
    }

    #[test]
    fn their_changes_come_in_and_mine_stay() {
        let base = body(vec![step("a", 4), step("b", 4), step("c", 1)]);
        let mut theirs = body(vec![step("a", 6), step("b", 8), step("n", 2)]);
        theirs.tasks[2].depends_on = vec!["b".into()];
        let mut mine = base.clone();
        mine.name = "Mine".into();
        mine.tasks[1].hours = 5;
        let (out, changes) = merge_body(&base, &theirs, &mine);
        let hours: Vec<(&str, u32)> = out.tasks.iter().map(|t| (t.key.as_str(), t.hours)).collect();
        assert_eq!(hours, [("a", 6), ("b", 5), ("n", 2)]);
        assert_eq!(out.name, "Mine");
        let kinds: Vec<_> = changes.iter().map(|c| (c.step.as_str(), c.what)).collect();
        assert_eq!(kinds, [
            ("a", ChangeKind::Changed),
            ("b", ChangeKind::Changed),
            ("c", ChangeKind::Removed),
            ("n", ChangeKind::Added),
        ]);
        assert_eq!(changes[1].says, ["yours is kept: estimate"]);
    }

    #[test]
    fn a_stamp_is_never_dropped_and_other_parts_merge() {
        let mut base = step("s", 1);
        base.rule.0 = StepRule { gate: Some(Gate { stamp: true, ..Default::default() }), ..Default::default() };
        let mut theirs = base.clone();
        theirs.rule.gate = None;
        theirs.rule.done_when = vec![Need::new("x", "")];
        let (out, says) = merge_step(&base, &theirs, &base.clone());
        assert!(is_stamp(&out.rule.gate));
        assert_eq!(out.rule.done_when.len(), 1);
        assert_eq!(says.len(), 2);
    }

    #[test]
    fn a_step_not_on_the_board_is_looked_through() {
        let mut c = step("c", 1);
        c.depends_on = vec!["b".into()];
        let mut b = step("b", 1);
        b.depends_on = vec!["a".into()];
        let w = body(vec![step("a", 1), b, c.clone()]);
        assert_eq!(waits_on(&w, &c, &|k| k != "b"), ["a"]);
    }
}
