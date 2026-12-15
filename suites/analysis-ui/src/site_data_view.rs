//! "From the site coordinates": what the last fill found, as proposals the
//! engineer accepts, and the eight ground profiles behind the Kzt proposal.

use dioxus::prelude::*;
use ses_calc_ui::SketchView;
use ses_criteria::site_data::{SiteDataSheet, SiteProposal, current};
use ses_criteria::{DesignCriteria, DirectionKzt};
use ses_ui::{Button, Wide};

/// Proposals with `current` and `accepted` taken from the draft being
/// edited (the server's copy is the last save).
pub fn live_proposals(sheet: &SiteDataSheet, c: &DesignCriteria) -> Vec<SiteProposal> {
    sheet
        .proposals
        .iter()
        .cloned()
        .map(|mut p| {
            p.current = current(c, &p.key);
            p.accepted = p
                .current
                .is_some_and(|v| (v - p.value).abs() <= 1e-9 * v.abs().max(1.0));
            p
        })
        .collect()
}

/// `2026-12-05` (UTC) from epoch milliseconds, without a date crate.
fn day(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn fmt(v: f64, unit: &str) -> String {
    let n = if v.abs() >= 100.0 {
        format!("{v:.0}")
    } else if unit == "°" {
        format!("{v:.6}")
    } else {
        format!("{v:.2}")
    };
    if unit.is_empty() {
        n
    } else if unit == "°" {
        format!("{n}°")
    } else {
        format!("{n} {unit}")
    }
}

#[component]
pub fn SiteDataPanel(
    sheet: SiteDataSheet,
    proposals: Vec<SiteProposal>,
    on_accept: EventHandler<Vec<(String, f64)>>,
) -> Element {
    let pending: Vec<(String, f64)> = proposals
        .iter()
        .filter(|p| !p.accepted && !p.reference_only)
        .map(|p| (p.key.clone(), p.value))
        .collect();
    let where_ = if sheet.matched_address.is_empty() {
        format!("{:.6}, {:.6}", sheet.lat, sheet.lon)
    } else {
        format!(
            "{} ({:.6}, {:.6})",
            sheet.matched_address, sheet.lat, sheet.lon
        )
    };
    let topo = sheet.topo.clone();
    rsx! {
        p { class: "muted", "Fetched {day(sheet.fetched_at_ms)} for {where_}. Nothing changes until you accept a value; a value you type yourself replaces the proposal." }
        if !sheet.problems.is_empty() {
            ul { class: "notes",
                for pr in sheet.problems.iter() {
                    li { "{pr}" }
                }
            }
        }
        div { class: "sheet-pod",
            table {
                thead {
                    tr {
                        th { "Value" }
                        th { "Proposed" }
                        th { "Source" }
                        th { "Now" }
                        th {}
                    }
                }
                tbody {
                    for prop in proposals.iter().cloned() {
                        tr { key: "{prop.key}",
                            td { "{prop.label}" }
                            td { class: "val", "{fmt(prop.value, &prop.unit)}" }
                            td { class: "src", "{prop.source}" }
                            td { class: "val",
                                match prop.current {
                                    Some(v) => fmt(v, &prop.unit),
                                    None => "—".to_string(),
                                }
                            }
                            td {
                                if prop.reference_only {
                                    span { class: "muted", "reference" }
                                } else if prop.accepted {
                                    span { class: "muted", "in use" }
                                } else {
                                    Button { small: true, onclick: move |_| on_accept.call(vec![(prop.key.clone(), prop.value)]), "Accept" }
                                }
                            }
                        }
                    }
                }
            }
        }
        for prop in proposals.iter().filter(|p| !p.notes.is_empty()) {
            h4 { key: "{prop.key}-notes", "{prop.label}" }
            ul { class: "notes",
                for n in prop.notes.iter() {
                    li { "{n}" }
                }
            }
        }
        if pending.len() > 1 {
            Button { onclick: move |_| on_accept.call(pending.clone()), "Accept all" }
        }
        if let Some(t) = topo {
            h4 { "Topography (ASCE 7 §26.8)" }
            div { class: "sheet-pod",
                table {
                    thead {
                        tr {
                            th { "Wind from" }
                            th { "Feature" }
                            th { "H" }
                            th { "Lh" }
                            th { "x" }
                            th { "K1" }
                            th { "K2" }
                            th { "K3" }
                            th { "Kzt" }
                            th { "Why" }
                        }
                    }
                    tbody {
                        for d in t.directions.iter() {
                            DirectionRow { key: "{d.from.id()}", d: d.clone(), governing: Some(d.from) == t.governing }
                        }
                    }
                }
                ul { class: "notes",
                    for n in t.notes.iter() {
                        li { "{n}" }
                    }
                    for c in t.cites.iter() {
                        li { "Coefficients from {c.label()}" if c.verify { " (still marked ? in the code library: verify)" } }
                    }
                }
            }
            if let Some(g) = t.directions.iter().find(|d| Some(d.from) == t.governing) {
                h4 { "Why wind from {g.from.id()} governs" }
                ul { class: "notes",
                    for c in g.checks.iter() {
                        li { key: "{c.label}", if c.ok { "✓ " } else { "✗ " } "{c.label}: {c.text}" }
                    }
                }
            }
            details {
                summary { "Ground profiles (check the pick before accepting Kzt)" }
                Wide {
                div { class: "snow-views",
                    for v in sheet.views.iter() {
                        figure { key: "{v.id}",
                            figcaption { "{v.title}" }
                            SketchView { sketch: v.sketch.clone(), on_pick: move |_: String| {} }
                        }
                    }
                }
                }
            }
        }
    }
}

#[component]
fn DirectionRow(d: DirectionKzt, governing: bool) -> Element {
    let f = d.feature.clone();
    let cell =
        |v: Option<f64>, dp: usize| v.map(|v| format!("{v:.dp$}")).unwrap_or_else(|| "—".into());
    let failed: Vec<String> = d
        .checks
        .iter()
        .filter(|c| !c.ok)
        .map(|c| format!("{}: {}", c.label, c.text))
        .collect();
    let why = if failed.is_empty() {
        d.note.clone()
    } else {
        failed.join("; ")
    };
    rsx! {
        tr { class: if governing { "governs" } else { "" },
            td { "{d.from.id()}" }
            td { {f.as_ref().map(|f| f.shape.label().to_string()).unwrap_or_else(|| "none".into())} }
            td { class: "val", {cell(f.as_ref().map(|f| f.h_ft), 0)} }
            td { class: "val", {cell(f.as_ref().map(|f| f.lh_ft), 0)} }
            td { class: "val", {cell(f.as_ref().map(|f| f.x_ft), 0)} }
            td { class: "val", {cell(f.as_ref().map(|f| f.k1), 3)} }
            td { class: "val", {cell(f.as_ref().map(|f| f.k2), 3)} }
            td { class: "val", {cell(f.as_ref().map(|f| f.k3), 3)} }
            td { class: "val", strong { "{d.kzt:.2}" } }
            td { class: "src", "{why}" }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn days_from_epoch_ms() {
        assert_eq!(super::day(0), "1970-01-01");
        assert_eq!(super::day(1_780_000_000_000), "2026-05-28");
    }
}
