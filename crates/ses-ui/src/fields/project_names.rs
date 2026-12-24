//! The project's values, for every number box on every sheet (ADR 0163).
//!
//! A page that keeps expressions provides [`ProjectNames`]: the design
//! criteria's numbers and what the other sheets work out. Every
//! [`super::EngineerInput`] that keeps expressions then takes one by name
//! (`seismic_sds`; `S_DS` and `sds` are read as the same), offers them on
//! Tab, and has a chain button that opens [`LinkPicker`], a list to search.
//!
//! A link is an expression that is one name: nothing else has to be kept,
//! printed or followed. `1.2*roof_trusses_left_dead` follows its sheet the
//! same way.

use dioxus::prelude::*;

use super::engineer_input::{EngineerInput, NameValue, read_with};
use crate::expr::format_number;
use crate::icons::Icon;

/// One value of the project, as an expression may name it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProjectName {
    /// What a link writes (`seismic_sds`). It never changes with what else
    /// the project holds.
    pub name: String,
    /// Its key, whose parts the name runs together (`roof_beam/support_a/dead`).
    pub key: String,
    /// The last part of it (`sds`), while that names one value only.
    pub short: Option<String>,
    pub label: String,
    /// What it belongs to ("Garage: main wind force resisting system").
    pub group: String,
    /// The sheet it comes from ("Design criteria", "Roof trusses").
    pub source: String,
    /// The id of that sheet. None: the design criteria.
    pub sheet: Option<String>,
    pub value: f64,
    pub unit: String,
}

impl ProjectName {
    pub fn as_name(&self) -> NameValue {
        NameValue { name: self.name.clone(), label: format!("{}, {}", self.source, self.label), value: self.value, unit: self.unit.clone() }
    }

    /// `S_DS, Seismic design (Design criteria)`.
    pub fn title(&self) -> String {
        if self.group.is_empty() {
            format!("{} ({})", self.label, self.source)
        } else {
            format!("{}, {} ({})", self.group, self.label, self.source)
        }
    }

    fn holds(&self, words: &[String]) -> bool {
        let all = format!("{} {} {} {} {}", self.source, self.group, self.label, self.name, self.name.replace('_', "")).to_lowercase();
        words.iter().all(|w| all.contains(w.as_str()) || all.contains(&w.replace('_', "")))
    }

    /// Whether a box in `unit` can hold it as it is. A plain number (S_DS)
    /// reads in any box, but it is no load.
    fn fits(&self, unit: &str) -> bool {
        no_unit(&self.unit) == no_unit(unit) && read_with(&self.name, unit, false, &[self.as_name()]).is_ok()
    }
}

/// The project's values the boxes below may name.
#[derive(Clone, Copy, PartialEq)]
pub struct ProjectNames(pub Signal<Vec<ProjectName>>);

fn no_unit(u: &str) -> bool {
    u == "g" || ses_formula::units::unit(u).is_none()
}

fn plain(s: &str) -> String {
    s.chars().filter(|c| *c != '_').flat_map(char::to_lowercase).collect()
}

/// The value `word` names: its name, its short name, or either with other
/// capitals and underscores (`S_DS`) when that fits one value only.
pub(super) fn find<'a>(word: &str, all: &'a [ProjectName]) -> Option<&'a ProjectName> {
    if let Some(p) = all.iter().find(|p| p.name == word).or_else(|| all.iter().find(|p| p.short.as_deref() == Some(word))) {
        return Some(p);
    }
    let w = plain(word);
    if w.is_empty() {
        return None;
    }
    let mut like = all.iter().filter(|p| plain(&p.name) == w || p.short.as_deref().is_some_and(|s| plain(s) == w));
    let one = like.next()?;
    like.next().is_none().then_some(one)
}

/// `text` with each project value written by its full name, and the values
/// it names. The sheet's own `names` win.
pub(super) fn resolve(text: &str, names: &[NameValue], all: &[ProjectName]) -> (String, Vec<NameValue>) {
    let Ok(parsed) = ses_formula::units::parse_qty(text) else { return (text.to_string(), Vec::new()) };
    let mut found: Vec<(String, NameValue)> = Vec::new();
    for word in parsed.names() {
        if names.iter().any(|n| n.name == word) {
            continue;
        }
        if let Some(p) = find(&word, all) {
            found.push((word, p.as_name()));
        }
    }
    let mut out = String::new();
    let mut word = String::new();
    // A blank at the end closes the last word.
    for c in text.chars().chain([' ']) {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        match found.iter().find(|(w, _)| *w == word) {
            Some((_, n)) => out.push_str(&n.name),
            None => out.push_str(&word),
        }
        word.clear();
        out.push(c);
    }
    out.pop();
    let mut used: Vec<NameValue> = Vec::new();
    for (_, n) in found {
        if !used.contains(&n) {
            used.push(n);
        }
    }
    (out, used)
}

/// The value `expr` is a link to: the expression is its name and no more.
pub(super) fn linked<'a>(expr: &str, names: &[NameValue], all: &'a [ProjectName]) -> Option<&'a ProjectName> {
    let e = expr.trim();
    if names.iter().any(|n| n.name == e) {
        return None;
    }
    all.iter().find(|p| p.name == e).or_else(|| all.iter().find(|p| p.short.as_deref() == Some(e)))
}

/// Project values that `word` may become. Those a box in `unit` takes as
/// they are come first; the rest need a step (`v_ns/(40 ft)` in a plf box).
pub(super) fn begins(word: &str, unit: &str, all: &[ProjectName], most: usize) -> Vec<NameValue> {
    let w = plain(word);
    if w.is_empty() || most == 0 {
        return Vec::new();
    }
    let short = |p: &&ProjectName| p.short.as_deref().is_some_and(|s| plain(s).starts_with(&w));
    let long = |p: &&ProjectName| plain(&p.name).starts_with(&w);
    let hits: Vec<&ProjectName> =
        all.iter().filter(short).chain(all.iter().filter(|p| !short(p) && long(p))).filter(|p| p.name != word).collect();
    let (fit, rest): (Vec<&ProjectName>, Vec<&ProjectName>) = hits.into_iter().partition(|p| p.fits(unit));
    fit.into_iter().chain(rest).take(most).map(ProjectName::as_name).collect()
}

/// Rows drawn at once; a search narrows the rest.
const SHOWN: usize = 150;

/// The list a chain button opens: the project's values this box can take,
/// by the sheet they come from.
#[component]
pub(super) fn LinkPicker(
    /// The box, as the page calls it.
    label: String,
    unit: String,
    /// The name the box itself goes by (`SDS`): the project's value of that
    /// name comes first.
    own: Option<String>,
    /// The name it is linked to now.
    now: Option<String>,
    on_pick: EventHandler<String>,
    /// A value in another unit was picked: the box needs an expression with
    /// it.
    on_start: EventHandler<String>,
    on_unlink: EventHandler<()>,
    on_close: EventHandler<()>,
) -> Element {
    // The cursor may still be in the box behind the list.
    use_effect(|| {
        spawn(async {
            let js = "await new Promise((r) => setTimeout(r, 30)); document.querySelector('.lk input')?.focus();";
            let _ = document::eval(js).await;
        });
    });
    let project = try_use_context::<ProjectNames>();
    let mut search = use_signal(String::new);
    let words: Vec<String> = search().to_lowercase().split_whitespace().map(str::to_string).collect();
    let all = project.map(|p| p.0.read().clone()).unwrap_or_default();
    let sorted: (Vec<ProjectName>, Vec<ProjectName>) = {
        let unit = unit.clone();
        let held = use_memo(use_reactive!(|(all, unit)| all.into_iter().partition(|p: &ProjectName| p.fits(&unit))));
        held()
    };
    let mut others = use_signal(|| false);
    let hits: Vec<ProjectName> = sorted.0.iter().filter(|p| p.holds(&words)).cloned().collect();
    let more: Vec<ProjectName> = sorted.1.iter().filter(|p| p.holds(&words)).cloned().collect();
    let first = hits.first().map(|p| p.name.clone());
    let more_count = more.len();
    let with_others = others() || (hits.is_empty() && more_count > 0);
    let count = hits.len() + if with_others { more_count } else { 0 };
    let groups = grouped(hits, more.into_iter().filter(|_| with_others), own.as_deref());
    let heading = if label.is_empty() { "Link to a project value".to_string() } else { format!("Link {label} to a project value") };
    rsx! {
        div {
            class: "lk-back",
            onclick: move |e| {
                e.stop_propagation();
                on_close.call(());
            },
            onkeydown: move |e: KeyboardEvent| {
                e.stop_propagation();
                if e.key() == Key::Escape {
                    on_close.call(());
                }
            },
            div {
                class: "lk",
                role: "dialog",
                aria_label: "{heading}",
                onclick: move |e| e.stop_propagation(),
                div { class: "lk-head",
                    h4 { "{heading}" }
                    button { class: "it-btn", r#type: "button", title: "Close", aria_label: "Close", onclick: move |_| on_close.call(()), "×" }
                }
                if let Some(n) = now.clone() {
                    div { class: "lk-now",
                        span { "Linked to " code { "{n}" } }
                        button { class: "btn small", r#type: "button", title: "Keep the number, stop following", onclick: move |_| on_unlink.call(()), "Unlink" }
                    }
                }
                EngineerInput {
                    compact: true,
                    text: search(),
                    autofocus: true,
                    kind: "search",
                    placeholder: "Search: sds, wind garage, truss left snow",
                    on_text: move |t| search.set(t),
                    on_enter: move |_| {
                        if let Some(n) = first.clone() {
                            on_pick.call(n);
                        }
                    },
                }
                div { class: "lk-list",
                    if count == 0 {
                        p { class: "eng-empty",
                            "Nothing in the project matches."
                        }
                    }
                    for (i , (head , ready , list)) in groups.into_iter().enumerate() {
                        div { key: "{i}", class: "lk-group",
                            h5 { "{head}" if !ready { em { " · in another unit: pick it, then finish the expression" } } }
                            for p in list {
                                button {
                                    key: "{p.name}",
                                    r#type: "button",
                                    class: if now.as_deref() == Some(p.name.as_str()) { "lk-row on" } else { "lk-row" },
                                    onclick: {
                                        let n = p.name.clone();
                                        move |_| if ready { on_pick.call(n.clone()) } else { on_start.call(n.clone()) }
                                    },
                                    span { class: "lk-label", "{p.label}" }
                                    code { "{p.name}" }
                                    b { "{format_number(p.value)} {p.unit}" }
                                }
                            }
                        }
                    }
                    if count > SHOWN {
                        p { class: "eng-empty", "{count - SHOWN} more. Type to narrow the list." }
                    }
                    if !with_others && more_count > 0 {
                        button { class: "btn small lk-more", r#type: "button", onclick: move |_| others.set(true),
                            "Show {more_count} in other units"
                        }
                    }
                }
            }
        }
    }
}

/// The first [`SHOWN`] of the values under their headings: the ones the box
/// takes as they are (`true`), the ones of the box's `own` name first, then
/// those in other units.
fn grouped(fit: Vec<ProjectName>, other: impl Iterator<Item = ProjectName>, own: Option<&str>) -> Vec<(String, bool, Vec<ProjectName>)> {
    let own = own.map(plain).filter(|o| !o.is_empty());
    let same = |p: &ProjectName| own.as_ref().is_some_and(|o| p.name.rsplit_once('_').is_some_and(|(_, last)| plain(last) == *o));
    let (likely, fit): (Vec<ProjectName>, Vec<ProjectName>) = fit.into_iter().partition(same);
    let mut out: Vec<(String, bool, Vec<ProjectName>)> = Vec::new();
    let all = likely.into_iter().map(|p| (p, true, true)).chain(fit.into_iter().map(|p| (p, true, false))).chain(other.map(|p| (p, false, false)));
    for (mut p, ready, likely) in all.take(SHOWN) {
        let head = if likely {
            p.label = p.title();
            "Likely".to_string()
        } else if p.group.is_empty() {
            p.source.clone()
        } else {
            format!("{}: {}", p.source, p.group)
        };
        match out.iter_mut().find(|(h, r, _)| *h == head && *r == ready) {
            Some((_, _, list)) => list.push(p),
            None => out.push((head, ready, vec![p])),
        }
    }
    out
}

/// The chain button of a box.
#[component]
pub(super) fn LinkButton(
    /// The value it is linked to, in words.
    to: Option<String>,
    compact: bool,
    onclick: EventHandler<()>,
) -> Element {
    let title = match &to {
        Some(t) => format!("Linked to {t}. It follows when that changes"),
        None => "Link to a project value: site, building, or another sheet's result".to_string(),
    };
    rsx! {
        button {
            class: if to.is_some() { "eng-chain on" } else { "eng-chain" },
            r#type: "button",
            // In a table, Tab goes from number to number.
            tabindex: if compact { "-1" } else { "0" },
            title: "{title}",
            aria_label: "{title}",
            onclick: move |e| {
                e.stop_propagation();
                onclick.call(());
            },
            Icon { name: "link" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, short: Option<&str>, value: f64, unit: &str) -> ProjectName {
        ProjectName { name: name.into(), short: short.map(Into::into), label: name.into(), source: "Design criteria".into(), value, unit: unit.into(), ..ProjectName::default() }
    }

    fn all() -> Vec<ProjectName> {
        vec![
            p("seismic_sds", Some("sds"), 0.52, "g"),
            p("snow_pg", Some("pg"), 40.0, "psf"),
            p("roof_left_dead", None, 1200.0, "lb"),
            p("roof_right_dead", None, 1300.0, "lb"),
        ]
    }

    #[test]
    fn a_value_is_found_the_way_an_engineer_writes_it() {
        for typed in ["S_DS", "sds", "SDS", "seismic_sds"] {
            let (t, used) = resolve(typed, &[], &all());
            assert_eq!((t.as_str(), used.len()), ("seismic_sds", 1), "{typed}");
            assert_eq!(read_with(&t, "g", false, &used).unwrap(), 0.52);
            assert_eq!(read_with(&t, "", false, &used).unwrap(), 0.52);
        }
        let (t, used) = resolve("1.2*roof_left_dead + 3 ft*pg*2 ft", &[], &all());
        assert_eq!((t.as_str(), used.len()), ("1.2*roof_left_dead + 3 ft*snow_pg*2 ft", 2));
        assert!((read_with(&t, "lb", false, &used).unwrap() - 1680.0).abs() < 1e-6);
        // The sheet's own name wins, and plain math is left alone.
        let own = [NameValue { name: "pg".into(), value: 1.0, ..NameValue::default() }];
        assert_eq!(resolve("2*pg", &own, &all()), ("2*pg".into(), vec![]));
        assert_eq!(resolve("8' 6\"", &[], &all()), ("8' 6\"".into(), vec![]));
        assert_eq!(resolve("dead", &[], &all()).1, vec![]);
    }

    #[test]
    fn a_link_is_a_name_alone() {
        assert!(linked("seismic_sds", &[], &all()).is_some());
        assert!(linked("1.0*seismic_sds", &[], &all()).is_none());
        assert!(linked("0.52", &[], &all()).is_none());
    }

    #[test]
    fn a_box_is_offered_what_it_can_take() {
        let names = |w: &str, unit: &str| begins(w, unit, &all(), 5).into_iter().map(|n| n.name).collect::<Vec<_>>();
        assert_eq!(names("s", "psf"), ["snow_pg", "seismic_sds"]);
        assert_eq!(names("SD", ""), ["seismic_sds"]);
        assert_eq!(names("roof", "lb"), ["roof_left_dead", "roof_right_dead"]);
        assert_eq!(names("roof", "plf").len(), 2, "roof_left_dead/(40 ft)");
        let g = grouped(all(), std::iter::empty(), Some("S_DS"));
        assert_eq!((g[0].0.as_str(), g[0].2.len(), g[0].2[0].name.as_str()), ("Likely", 1, "seismic_sds"));
        let words = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert!(all()[2].holds(&words("left criteria")) && !all()[2].holds(&words("right")));
        assert!(all()[0].holds(&words("s_ds")));
    }
}
