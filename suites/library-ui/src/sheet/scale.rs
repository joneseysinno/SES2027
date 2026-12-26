//! The scale of each view on a sheet: picked, read from the sheet, or found
//! from a line of known length.

use dioxus::prelude::*;
use ses_ports::NodeRef;
use ses_ui::{Button, Choice, ChoiceEntry, Doc, DocSpec, NumberEntry, SaveState, Stored, TextEntry, use_get};
use ses_units::{Format, Length, Precision, Style};
use suite_library::client;
use suite_library::markup::{ScaleView, ScalesDto, SheetScales, scale_at};

use super::Tool;

/// Inches of paper to a foot, as written on drawings.
const TO_A_FOOT: [(&str, f64); 13] = [
    ("1/16\"", 0.0625), ("3/32\"", 0.09375), ("1/8\"", 0.125), ("3/16\"", 0.1875), ("1/4\"", 0.25), ("3/8\"", 0.375), ("1/2\"", 0.5),
    ("3/4\"", 0.75), ("1\"", 1.0), ("1 1/2\"", 1.5), ("3\"", 3.0), ("6\"", 6.0), ("Full size: 12\"", 12.0),
];
/// Feet to an inch of paper, on site plans.
const TO_AN_INCH: [f64; 7] = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 100.0];

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs())
}

/// A scale found from a drawn line, off by no more than the pointer is, is
/// the usual scale next to it.
fn usual(found: f64) -> f64 {
    let all = TO_A_FOOT.iter().map(|(_, i)| 1.0 / i).chain(TO_AN_INCH);
    all.min_by(|a, b| (a / found - 1.0).abs().total_cmp(&(b / found - 1.0).abs())).filter(|s| (s / found - 1.0).abs() < 0.01).unwrap_or(found)
}

pub(super) fn label(ft_per_in: f64) -> String {
    if let Some((says, _)) = TO_A_FOOT.iter().find(|(_, i)| same(1.0 / i, ft_per_in)) {
        return format!("{says} = 1'-0\"");
    }
    let ft = format!("{ft_per_in:.3}");
    format!("1\" = {}'", ft.trim_end_matches('0').trim_end_matches('.'))
}

/// The length between a dimension's ends, by the scale at its middle.
pub(super) fn length(views: &[ScaleView], points: &[[f64; 2]]) -> String {
    let [a, b] = points else { return String::new() };
    let Some(ft_per_in) = scale_at(views, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]) else {
        return "No scale here".into();
    };
    // No finer than the pointer can place an end: about 1/100 in of paper.
    let finest = match ft_per_in {
        s if s >= 2.0 => 1,
        s if s >= 0.6 => 4,
        _ => 8,
    };
    let feet = paper_in(a, b) * ft_per_in;
    Format::new(Style::FeetInches, Precision::Fraction(finest)).format(Length::from_ft_f64(feet))
}

fn paper_in(a: &[f64; 2], b: &[f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]) / 72.0
}

pub(super) fn scales_doc(filing: NodeRef, edition: NodeRef, page: u32) -> DocSpec<SheetScales> {
    let path = client::scales(filing, edition, page);
    let save = path.clone();
    let stored = |s: ScalesDto| Stored { doc: s.scales, revision: s.version };
    DocSpec::new(
        move |api| {
            let path = path.clone();
            async move { api.get::<ScalesDto>(&path).await.map(stored) }
        },
        move |api, draft: SheetScales, version| {
            let path = format!("{save}&version={version}");
            async move { api.put::<_, ScalesDto>(&path, &draft).await.map(stored) }
        },
    )
}

/// Give the smallest view round `at` this scale, or the whole sheet when no
/// view is there.
fn set_at(scales: &mut SheetScales, at: [f64; 2], size: [f64; 2], ft_per_in: f64) {
    let area = |r: [f64; 4]| (r[2] - r[0]) * (r[3] - r[1]);
    let inside = |r: [f64; 4]| at[0] >= r[0] && at[0] <= r[2] && at[1] >= r[1] && at[1] <= r[3];
    match scales.views.iter_mut().filter(|v| inside(v.rect)).min_by(|a, b| area(a.rect).total_cmp(&area(b.rect))) {
        Some(v) => v.ft_per_in = ft_per_in,
        None => scales.views.push(whole(size, ft_per_in)),
    }
}

fn whole(size: [f64; 2], ft_per_in: f64) -> ScaleView {
    ScaleView { name: "Whole sheet".into(), rect: [0.0, 0.0, size[0], size[1]], ft_per_in }
}

#[component]
pub(super) fn ScalePanel(doc: Doc<SheetScales>, filing: NodeRef, edition: NodeRef, page: u32, size: [f64; 2], can_work: bool, tool: Signal<Tool>) -> Element {
    let written = use_get::<Vec<f64>>(move || client::written_scales(filing, edition, page));
    let written = match &*written.read() {
        Some(Ok(w)) => w.clone(),
        _ => vec![],
    };
    let views = doc.get().unwrap_or_default().views;
    let loaded = doc.get().is_some();
    let mut all: Vec<f64> = written.clone();
    for s in TO_A_FOOT.iter().map(|(_, i)| 1.0 / i).chain(TO_AN_INCH).chain(views.iter().map(|v| v.ft_per_in)) {
        if !all.iter().any(|a| same(*a, s)) {
            all.push(s);
        }
    }
    let choices: Vec<Choice> = all
        .iter()
        .enumerate()
        .map(|(i, s)| Choice { id: i.to_string(), label: label(*s), group: if i < written.len() { "Written on this sheet".into() } else { "Usual scales".into() }, ..Default::default() })
        .collect();
    let now = tool();
    rsx! {
        h4 { "Scale" }
        div { class: "sh-box",
            if loaded && views.is_empty() {
                p { class: "muted", "No scale yet, so dimensions cannot read a length." }
                if can_work {
                    for s in written.clone() {
                        Button { key: "{s}", small: true, onclick: move |_| doc.edit(|d| d.views.push(whole(size, s))), "Use {label(s)} for the whole sheet" }
                    }
                    if written.is_empty() {
                        Button { small: true, onclick: move |_| doc.edit(|d| d.views.push(whole(size, 4.0))), "Set one for the whole sheet" }
                    }
                }
            }
            for (i, v) in views.iter().cloned().enumerate() {
                div { key: "{i}",
                    if can_work {
                        TextEntry { text: v.name.clone(), compact: true, live: false,
                            on_text: move |t| doc.edit(|d| if let Some(v) = d.views.get_mut(i) { v.name = t }) }
                        ChoiceEntry { compact: true, choices: choices.clone(),
                            choice: all.iter().position(|s| same(*s, v.ft_per_in)).unwrap_or(0).to_string(),
                            on_choice: { let all = all.clone(); move |c: String| {
                                if let Some(s) = c.parse::<usize>().ok().and_then(|c| all.get(c)) {
                                    doc.edit(|d| if let Some(v) = d.views.get_mut(i) { v.ft_per_in = *s });
                                }
                            } } }
                        Button { small: true, onclick: move |_| doc.edit(|d| { if i < d.views.len() { d.views.remove(i); } }), "Remove" }
                    } else {
                        p { "{v.name}: {label(v.ft_per_in)}" }
                    }
                }
            }
            if can_work {
                div { class: "sh-tools",
                    Button { small: true, primary: now == Tool::Area, onclick: move |_| tool.set(Tool::Area), "Box a view" }
                    Button { small: true, primary: now == Tool::Line, onclick: move |_| tool.set(Tool::Line), "Find from a length" }
                }
                if now == Tool::Area {
                    p { class: "muted", "Drag a box round a detail to give it its own scale." }
                }
                if now == Tool::Line {
                    p { class: "muted", "Draw along something whose length is written on the sheet." }
                }
            }
            if !matches!(doc.status(), SaveState::Saved | SaveState::Loading) {
                {doc.status_bar()}
            }
        }
    }
}

/// The length of a drawn line, typed, gives the scale.
#[component]
pub(super) fn Calibrate(doc: Doc<SheetScales>, line: [[f64; 2]; 2], size: [f64; 2], on_done: EventHandler<()>) -> Element {
    let mut feet = use_signal(|| None::<f64>);
    let paper = paper_in(&line[0], &line[1]);
    let found = feet().filter(|f| *f > 0.0 && paper > 0.0).map(|f| usual(f / paper));
    rsx! {
        h4 { "How long is that line?" }
        div { class: "sh-box",
            NumberEntry { compact: true, value: feet(), unit: "ft", placeholder: "24'-6\"", on_value: move |v| feet.set(v) }
            if let Some(s) = found {
                p { class: "muted", "That makes the scale {label(s)}." }
            }
            div { class: "sh-tools",
                Button { small: true, primary: true, disabled: found.is_none(), onclick: move |_| {
                    if let Some(s) = found {
                        let at = [(line[0][0] + line[1][0]) / 2.0, (line[0][1] + line[1][1]) / 2.0];
                        doc.edit(|d| set_at(d, at, size, s));
                    }
                    on_done.call(());
                }, "Use it" }
                Button { small: true, onclick: move |_| on_done.call(()), "Cancel" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_read_as_they_are_written() {
        assert_eq!(label(4.0), "1/4\" = 1'-0\"");
        assert_eq!(label(1.0 / 0.09375), "3/32\" = 1'-0\"");
        assert_eq!(label(20.0), "1\" = 20'");
        assert_eq!(label(4.05), "1\" = 4.05'");
        // A line drawn a hair short, and a sheet printed at an odd size.
        assert_eq!((usual(4.02), usual(4.2)), (4.0, 4.2));
    }

    #[test]
    fn one_line_on_paper_is_longer_on_a_plan_than_in_its_detail() {
        let mut s = SheetScales { views: vec![whole([1000.0, 800.0], 4.0)] };
        s.views.push(ScaleView { name: "Detail".into(), rect: [500.0, 500.0, 700.0, 700.0], ft_per_in: 1.0 });
        assert_eq!(length(&s.views, &[[0.0, 0.0], [225.0, 0.0]]), "12'-6\"");
        assert_eq!(length(&s.views, &[[510.0, 600.0], [663.0, 600.0]]), "2'-1 1/2\"");
        assert_eq!(length(&[], &[[0.0, 0.0], [72.0, 0.0]]), "No scale here");
        // 72 points drawn over a wall written 10 ft.
        set_at(&mut s, [600.0, 600.0], [1000.0, 800.0], 10.0);
        assert_eq!((s.views[0].ft_per_in, s.views[1].ft_per_in), (4.0, 10.0));
    }
}
