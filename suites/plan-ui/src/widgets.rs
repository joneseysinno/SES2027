//! Small pieces the planning screens share.

use dioxus::prelude::*;
use ses_ports::auth::PersonDto;
use ses_ports::{NodeRef, Role};
use ses_ui::{EngineerInput, Status, Tone, status_badge, use_directory};
use suite_plan::dto::{DEPARTMENTS, Stage};
use suite_plan::schedule::parse_date;

#[derive(Clone, Copy)]
struct Shown(Stage);

impl Status for Shown {
    fn label(self) -> &'static str {
        self.0.label()
    }
    fn tone(self) -> Tone {
        match self.0 {
            Stage::Todo => Tone::Neutral,
            Stage::Doing => Tone::Info,
            Stage::Review => Tone::Warn,
            Stage::Done => Tone::Ok,
        }
    }
}

pub(crate) fn stage_badge(stage: Stage) -> Element {
    status_badge(Shown(stage))
}

/// `2027-01-04` -> `Mon Jan 4`.
pub(crate) fn short_date(s: &str) -> String {
    match parse_date(s) {
        Some(d) => {
            let wd = &format!("{}", d.weekday())[..3];
            let mon = &format!("{}", d.month())[..3];
            format!("{wd} {mon} {}", d.day())
        }
        None => s.to_string(),
    }
}

/// A CSS modifier for a department's colour (`dept eng`). An old name reads
/// as its new one, so "Construction Management" cards keep their colour.
pub(crate) fn dept_class(department: &str) -> &'static str {
    match ses_ports::current_work_name(department)
        .to_ascii_lowercase()
        .as_str()
    {
        "office" => "d-office",
        "engineering" => "d-eng",
        "drafting" => "d-draft",
        "construction support" => "d-cs",
        _ => "d-other",
    }
}

#[component]
pub(crate) fn DeptPill(name: String) -> Element {
    if name.is_empty() {
        return rsx! {};
    }
    rsx! { span { class: "dept {dept_class(&name)}", "{name}" } }
}

/// Roles that usually do a department's work, for ordering people pickers.
fn roles_for(department: &str) -> &'static [Role] {
    match department.to_ascii_lowercase().as_str() {
        "engineering" => &[Role::Engineer],
        "drafting" => &[Role::Drafter],
        "office" => &[Role::Admin, Role::Accountant, Role::Billing],
        _ => &[],
    }
}

/// Active people, the ones whose role fits `department` first.
pub(crate) fn people_for(department: &str) -> Vec<PersonDto> {
    let directory = use_directory();
    let mut people: Vec<PersonDto> = match &*directory.read() {
        Some(Ok(list)) => list.iter().filter(|p| p.active).cloned().collect(),
        _ => Vec::new(),
    };
    let fits = roles_for(department);
    people.sort_by_key(|p| {
        (
            !p.roles.iter().any(|r| fits.contains(r)),
            p.name.to_ascii_lowercase(),
        )
    });
    people
}

fn roles_label(p: &PersonDto) -> String {
    p.roles
        .iter()
        .map(|r| r.label())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Pick a person (or nobody). Suggests people whose role fits `department`.
#[component]
pub(crate) fn PersonPicker(
    value: Option<NodeRef>,
    #[props(default)] department: String,
    #[props(default)] disabled: bool,
    #[props(default = "Unassigned".to_string())] none_label: String,
    on_pick: EventHandler<Option<NodeRef>>,
) -> Element {
    let people = people_for(&department);
    let current = value.map(|v| v.to_string()).unwrap_or_default();
    rsx! {
        select { value: "{current}", disabled,
            onchange: move |e: FormEvent| on_pick.call(e.value().parse::<NodeRef>().ok()),
            option { value: "", selected: current.is_empty(), "{none_label}" }
            for p in people.iter() {
                option { key: "{p.id}", value: "{p.id}", selected: current == p.id.to_string(),
                    if p.roles.is_empty() { "{p.name}" } else { "{p.name} · {roles_label(p)}" }
                }
            }
        }
    }
}

/// Text input with the standard departments offered.
#[component]
pub(crate) fn DepartmentInput(
    value: String,
    #[props(default)] disabled: bool,
    on_change: EventHandler<String>,
) -> Element {
    rsx! {
        EngineerInput { compact: true, text: value, list: "plan-departments", disabled, placeholder: "Department", live: false,
            on_text: move |t: String| on_change.call(t) }
        datalist { id: "plan-departments",
            for d in DEPARTMENTS.iter() {
                option { key: "{d}", value: "{d}" }
            }
        }
    }
}

/// `1 task` / `3 tasks`.
pub(crate) fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_dates() {
        assert_eq!(short_date("2027-01-04"), "Mon Jan 4");
        assert_eq!(short_date("nope"), "nope");
    }

    #[test]
    fn departments_have_colours() {
        for d in DEPARTMENTS {
            assert_ne!(dept_class(d), "d-other", "{d}");
        }
    }
}
