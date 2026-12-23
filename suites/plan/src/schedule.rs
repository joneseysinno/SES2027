//! Working-day dates and a small critical-path pass.
//!
//! Templates say "starts N working days after the job starts, takes D working
//! days, waits on these tasks". [`schedule`] turns that into real dates with a
//! forward pass in dependency order: a task starts on the later of its own
//! offset and the working day after its last predecessor finishes. That is
//! the "early start" half of the critical path method; it is all a residential
//! job needs, and it keeps a plan honest when someone moves the start date.

use std::collections::{BTreeMap, BTreeSet};

use time::{Date, Duration, Weekday, macros::format_description};

use crate::dto::TemplateBody;

pub fn parse_date(s: &str) -> Option<Date> {
    Date::parse(s.trim(), &format_description!("[year]-[month]-[day]")).ok()
}

pub fn fmt_date(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month() as u8, d.day())
}

pub fn is_workday(d: Date) -> bool {
    !matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday)
}

/// The day itself if it is a working day, else the next one.
pub fn on_or_after(mut d: Date) -> Date {
    while !is_workday(d) {
        d += Duration::days(1);
    }
    d
}

/// `n` working days after `d` (which is first moved onto a working day).
pub fn add_workdays(d: Date, n: u32) -> Date {
    let mut d = on_or_after(d);
    for _ in 0..n {
        d = on_or_after(d + Duration::days(1));
    }
    d
}

/// Working days from `a` to `b` (0 when the same day; negative if `b` is
/// earlier). Weekend ends count from the next working day.
pub fn workdays_between(a: Date, b: Date) -> i64 {
    let (lo, hi, sign) = if a <= b { (a, b, 1) } else { (b, a, -1) };
    let (lo, hi) = (on_or_after(lo), on_or_after(hi));
    let mut n = 0;
    let mut d = lo;
    while d < hi {
        d += Duration::days(1);
        if is_workday(d) {
            n += 1;
        }
    }
    sign * n
}

/// One thing to place on the calendar.
#[derive(Debug, Clone)]
pub struct Item<K> {
    pub key: K,
    /// Earliest start, working days after the job start.
    pub offset: u32,
    /// Working days it takes; 0 and 1 both mean one day.
    pub days: u32,
    pub depends_on: Vec<K>,
}

/// Keys in an order where every task comes after the tasks it waits on.
/// Ties keep the input order. Unknown dependencies are ignored here
/// (validation reports them); a cycle is an error naming one task in it.
pub fn dependency_order<K: Ord + Clone>(items: &[Item<K>]) -> Result<Vec<K>, K> {
    let known: BTreeSet<&K> = items.iter().map(|i| &i.key).collect();
    let mut done: BTreeSet<K> = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    while out.len() < items.len() {
        let before = out.len();
        for item in items {
            if done.contains(&item.key) {
                continue;
            }
            let ready = item
                .depends_on
                .iter()
                .all(|d| !known.contains(d) || done.contains(d));
            if ready {
                done.insert(item.key.clone());
                out.push(item.key.clone());
            }
        }
        if out.len() == before {
            let stuck = items
                .iter()
                .find(|i| !done.contains(&i.key))
                .map(|i| i.key.clone())
                .expect("something is left");
            return Err(stuck);
        }
    }
    Ok(out)
}

/// Start and due date (inclusive) for every item.
pub fn schedule<K: Ord + Clone>(
    start: Date,
    items: &[Item<K>],
) -> Result<BTreeMap<K, (Date, Date)>, K> {
    let order = dependency_order(items)?;
    let by_key: BTreeMap<&K, &Item<K>> = items.iter().map(|i| (&i.key, i)).collect();
    let mut out: BTreeMap<K, (Date, Date)> = BTreeMap::new();
    for key in order {
        let item = by_key[&key];
        let mut s = add_workdays(start, item.offset);
        for dep in &item.depends_on {
            if let Some((_, due)) = out.get(dep) {
                let after = add_workdays(*due, 1);
                if after > s {
                    s = after;
                }
            }
        }
        let due = add_workdays(s, item.days.max(1) - 1);
        out.insert(key, (s, due));
    }
    Ok(out)
}

/// Dates for a template laid out from `start`, by task key.
pub fn schedule_template(
    body: &TemplateBody,
    start: Date,
) -> Result<BTreeMap<String, (Date, Date)>, String> {
    let items: Vec<Item<String>> = body
        .tasks
        .iter()
        .map(|t| Item {
            key: t.key.clone(),
            offset: t.offset,
            days: t.days,
            depends_on: t.depends_on.clone(),
        })
        .collect();
    schedule(start, &items).map_err(|k| format!("Tasks wait on each other in a circle (at {k})"))
}

/// A fixed Monday for measuring templates (dates themselves do not matter).
fn reference_monday() -> Date {
    time::macros::date!(2027 - 01 - 04)
}

/// Working days from the template's first start to its last finish.
pub fn template_span(body: &TemplateBody) -> u32 {
    let start = reference_monday();
    match schedule_template(body, start) {
        Ok(dates) => dates
            .values()
            .map(|(_, due)| workdays_between(start, *due) + 1)
            .max()
            .unwrap_or(0) as u32,
        Err(_) => 0,
    }
}

/// Everything wrong with a template, as sentences. Empty when it is usable.
pub fn problems(body: &TemplateBody) -> Vec<String> {
    let mut out = Vec::new();
    if body.name.trim().is_empty() {
        out.push("The template needs a name.".to_string());
    }
    let mut phase_keys = BTreeSet::new();
    for p in &body.phases {
        if p.key.trim().is_empty() || p.name.trim().is_empty() {
            out.push("Every phase needs a name.".to_string());
        } else if !phase_keys.insert(p.key.as_str()) {
            out.push(format!("Two phases share the key \"{}\".", p.key));
        }
    }
    let mut task_keys = BTreeSet::new();
    for t in &body.tasks {
        if t.key.trim().is_empty() || t.name.trim().is_empty() {
            out.push("Every task needs a name.".to_string());
            continue;
        }
        if !task_keys.insert(t.key.as_str()) {
            out.push(format!("Two tasks share the key \"{}\".", t.key));
        }
        if !phase_keys.contains(t.phase.as_str()) {
            out.push(format!("\"{}\" is not in any phase.", t.name));
        }
        if t.department.trim().is_empty() {
            out.push(format!("\"{}\" needs a department.", t.name));
        }
        if t.days > 250 || t.offset > 1000 {
            out.push(format!("\"{}\" is scheduled too far out.", t.name));
        }
    }
    for t in &body.tasks {
        for d in &t.depends_on {
            if d == &t.key {
                out.push(format!("\"{}\" waits on itself.", t.name));
            } else if !task_keys.contains(d.as_str()) {
                out.push(format!("\"{}\" waits on a task that is not in the template.", t.name));
            }
        }
        out.extend(t.rule.problems(&t.name, &|k| task_keys.contains(k)));
    }
    if out.is_empty()
        && let Err(e) = schedule_template(body, reference_monday())
    {
        out.push(format!("{e}."));
    }
    out
}

/// A key made from a name: lower case words joined by dashes, unique among
/// `taken`.
pub fn make_key(name: &str, taken: &BTreeSet<String>) -> String {
    let mut base = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c.to_ascii_lowercase());
        } else if !base.ends_with('-') && !base.is_empty() {
            base.push('-');
        }
    }
    let base = base.trim_end_matches('-').chars().take(40).collect::<String>();
    let base = if base.is_empty() { "item".to_string() } else { base };
    if !taken.contains(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|k| !taken.contains(k))
        .expect("some suffix is free")
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn working_days_skip_weekends() {
        // 2027-01-01 is a Friday.
        assert_eq!(add_workdays(date!(2027 - 01 - 01), 0), date!(2027 - 01 - 01));
        assert_eq!(add_workdays(date!(2027 - 01 - 01), 1), date!(2027 - 01 - 04));
        assert_eq!(add_workdays(date!(2027 - 01 - 02), 0), date!(2027 - 01 - 04));
        assert_eq!(add_workdays(date!(2027 - 01 - 04), 5), date!(2027 - 01 - 11));
        assert_eq!(workdays_between(date!(2027 - 01 - 01), date!(2027 - 01 - 04)), 1);
        assert_eq!(workdays_between(date!(2027 - 01 - 04), date!(2027 - 01 - 01)), -1);
        assert_eq!(workdays_between(date!(2027 - 01 - 04), date!(2027 - 01 - 11)), 5);
    }

    #[test]
    fn tasks_wait_for_what_they_depend_on() {
        let items = vec![
            Item { key: "c", offset: 0, days: 1, depends_on: vec!["b"] },
            Item { key: "a", offset: 0, days: 3, depends_on: vec![] },
            Item { key: "b", offset: 1, days: 2, depends_on: vec!["a"] },
            Item { key: "d", offset: 10, days: 1, depends_on: vec!["a"] },
        ];
        let s = schedule(date!(2027 - 01 - 04), &items).unwrap();
        assert_eq!(s["a"], (date!(2027 - 01 - 04), date!(2027 - 01 - 06)));
        // b's own offset (Tue) is earlier than a's finish, so it waits for a.
        assert_eq!(s["b"], (date!(2027 - 01 - 07), date!(2027 - 01 - 08)));
        // c follows b across the weekend.
        assert_eq!(s["c"], (date!(2027 - 01 - 11), date!(2027 - 01 - 11)));
        // d's offset is later than a's finish, so the offset wins.
        assert_eq!(s["d"].0, date!(2027 - 01 - 18));
    }

    #[test]
    fn a_circle_is_reported() {
        let items = vec![
            Item { key: 1, offset: 0, days: 1, depends_on: vec![2] },
            Item { key: 2, offset: 0, days: 1, depends_on: vec![1] },
        ];
        assert!(schedule(date!(2027 - 01 - 04), &items).is_err());
    }

    #[test]
    fn keys_from_names() {
        let mut taken = BTreeSet::new();
        assert_eq!(make_key("Framing plan (L1)", &taken), "framing-plan-l1");
        taken.insert("framing-plan-l1".to_string());
        assert_eq!(make_key("Framing plan (L1)", &taken), "framing-plan-l1-2");
        assert_eq!(make_key("!!", &taken), "item");
    }
}
