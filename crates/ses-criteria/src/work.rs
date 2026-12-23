//! A criteria sheet's worked steps (ADR 0132).
//!
//! A criteria sheet is lines in pods. What stands behind a line is a formula
//! or a table row of the code library, which the [`Frame`] evaluated. A
//! traced frame keeps each one as it ran, so the sheet's steps are the
//! library's own formulas with the numbers they were given. Nothing here is
//! typed a second time, and a step cannot differ from the sheet: it is what
//! the sheet ran.

use ses_calc::sketch::{Item, View};
use ses_calc::work::{StepTable, Work, WorkStep};
use ses_check::CalcError;

use crate::frame::{Frame, Worked};
use crate::sheet::{SheetLine, SheetPod};
use crate::site::DesignCriteria;

/// A criteria sheet as every result view reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CriteriaWork {
    pub pods: Vec<SheetPod>,
    /// Tables the sheet shows beside its pods (snow by roof, weights).
    pub tables: Vec<StepTable>,
    pub views: Vec<View>,
    pub work: Work,
    /// Notes and assumptions, printed at the end.
    pub notes: Vec<String>,
}

const FLAT_ROOF: &str = "Flat roof snow (sheet factors)";

fn table(title: &str, head: &[&str], rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: Vec::new(), title: title.into(), head: head.iter().map(|h| h.to_string()).collect(), rows }
}

/// The sheet of `method` for `c`, with its work. `None`: not a criteria
/// sheet.
pub fn criteria_work(method: &str, c: &DesignCriteria) -> Option<Result<CriteriaWork, CalcError>> {
    let frame = c.frame().traced();
    let mut out = CriteriaWork::default();
    // Wind: a picture for each pod's steps, and its own short list.
    let mut pictures: Vec<(String, View)> = Vec::new();
    let mut key = None;
    let mut settled = Work::default();
    let sheet = match method {
        crate::SITE_ID => crate::evaluate_site_sheet_in(c, &frame).map(|s| {
            out.pods = s.pods;
            out.notes = s.assumptions;
        }),
        crate::SNOW_ID => {
            frame.at(FLAT_ROOF);
            crate::evaluate_snow_in(c, &frame).map(|s| {
            let n = |v: f64| ses_calc::page_sheet::fmt_num(v);
            if !s.roofs.is_empty() {
                out.tables.push(table(
                    "Sloped roof snow ps",
                    &["Roof", "Ce", "Ct", "Cs", "pf, psf", "ps, psf", "pm, psf", "Uniform, psf"],
                    s.roofs
                        .iter()
                        .map(|r| vec![r.name.clone(), n(r.ce), n(r.ct), n(r.cs), n(r.pf), n(r.ps), r.pm.map(n).unwrap_or_else(|| "—".into()), n(r.uniform)])
                        .collect(),
                ));
            }
            out.pods = s.pods;
            out.pods.push(SheetPod { id: "roof_snow".into(), title: FLAT_ROOF.into(), lines: s.lines, notes: vec![] });
            out.views = own_items(s.views);
            out.notes = s.assumptions;
            })
        }
        crate::SEISMIC_BUILDING_ID => {
            let s = crate::seismic_building(c, &frame);
            let n = |v: f64| ses_calc::page_sheet::fmt_num(v);
            let pieces: Vec<_> = s.pieces.iter().filter(|p| p.in_w).collect();
            if !pieces.is_empty() {
                out.tables.push(table(
                    "Seismic weight",
                    &["Component", "Level, ft", "psf", "Area, ft²", "Weight, kips"],
                    pieces
                        .iter()
                        .map(|p| vec![p.name.clone(), p.elevation_ft.map(n).unwrap_or_else(|| "—".into()), n(p.psf), n(p.area_ft2), n(p.psf * p.area_ft2 / 1000.0)])
                        .collect(),
                ));
            }
            if !s.levels.is_empty() {
                out.tables.push(table(
                    "Force at each level",
                    &["Level", "Height, ft", "Weight, kips", "Force, kips"],
                    s.levels.iter().map(|l| vec![l.name.clone(), n(l.elevation_ft), n(l.weight_kips), n(l.force_kips)]).collect(),
                ));
            }
            out.pods = s.pods;
            out.views = own_items(s.views);
            out.notes = s.notes;
            Ok(())
        }
        crate::WIND_BUILDING_ID => {
            let s = crate::wind_building(c, &frame);
            pictures = crate::wind_views::building_pictures(c, &s, &c.frame());
            key = Some(crate::wind_views::building_key(c, &s));
            let plain = c.frame();
            settled = Work {
                basis: crate::wind_audit::basis(&plain, "Ch. 26 to 28"),
                checks: crate::wind_audit::building_checks(c, &s, &plain),
                passes_on: crate::wind_views::building_table(c, &s),
                diagram: own_items(s.views.clone()).into_iter().next(),
                second: crate::wind_audit::building_second(c, &s, &plain),
                ..Default::default()
            };
            (out.pods, out.views, out.notes) = (s.pods, own_items(s.views), s.notes);
            Ok(())
        }
        crate::WIND_CC_ID => {
            let s = crate::wind_cc(c, &frame);
            pictures = crate::wind_views::cc_pictures(c, &s, &c.frame());
            key = Some(crate::wind_views::cc_key(c, &s));
            out.tables.extend(crate::wind_views::cc_table(c, &s));
            let plain = c.frame();
            settled = Work {
                basis: crate::wind_audit::basis(&plain, "Ch. 26 and 30"),
                checks: crate::wind_audit::cc_checks(c, &s, &plain),
                passes_on: crate::wind_audit::cc_passes_on(c, &s),
                diagram: s.views.first().cloned(),
                second: crate::wind_audit::cc_second(c, &s, &plain),
                ..Default::default()
            };
            (out.pods, out.views, out.notes) = (s.pods, own_items(s.views), s.notes);
            Ok(())
        }
        crate::BUILDING_CRITERIA_ID => {
            let s = crate::building_criteria(c, &frame);
            out.pods = s.pods;
            out.notes = s.problems.into_iter().chain(s.notes).collect();
            Ok(())
        }
        crate::GEOMETRY_ID => crate::evaluate_geometry(c).map(|s| {
            (out.pods, out.views) = (s.pods, own_items(s.views));
            out.notes = s.problems.into_iter().chain(s.assumptions).collect();
        }),
        crate::BUILDING_LOADS_ID => crate::evaluate_building_loads(c).map(|s| {
            for x in s.surfaces {
                let k = |f: &str| format!("surface/{}/{f}", x.id);
                let mut lines = vec![
                    SheetLine::num(&k("dead"), "D", "Dead load", x.dead_psf, "psf", "entered"),
                    SheetLine::num(&k("live"), "L", &format!("Live load, {}", x.occupancy_label), x.live_psf, "psf", x.live_source),
                ];
                if let Some(g) = x.governing_roof_psf {
                    lines.push(SheetLine::num(&k("roof"), "", "Governing roof load", g, "psf", "larger of roof live and snow"));
                }
                for l in x.loads {
                    lines.push(SheetLine { value: l.psf, ..SheetLine::num(&k(&l.symbol), &l.symbol, &l.label, 0.0, "psf", l.source) });
                }
                out.pods.push(SheetPod { id: x.id, title: x.name, lines, notes: x.concentrated_note.into_iter().collect() });
            }
            out.notes = s.assumptions;
        }),
        _ => return None,
    };
    Some(sheet.map(|()| {
        out.work = steps(&out.pods, frame.worked());
        out.work.key = key.unwrap_or_else(|| key_lines(&out.pods));
        (out.work.basis, out.work.checks, out.work.passes_on) = (settled.basis, settled.checks, settled.passes_on);
        (out.work.diagram, out.work.second) = (settled.diagram, settled.second);
        let of: Vec<(String, String)> = out.work.steps.iter().map(|s| (s.n.clone(), s.group.clone())).collect();
        for (n, group) in of {
            for v in own_items(pictures.iter().filter(|(t, _)| *t == group).map(|(_, v)| v.clone()).collect()) {
                out.work.add_view(&n, v);
            }
        }
        out
    }))
}

/// The report's pictures without the building's own sizes, which the
/// geometry sheet draws: a picture shows what its sheet is responsible for.
/// Done here and not in the sheet, whose stored result keeps its drawing.
fn own_items(mut views: Vec<View>) -> Vec<View> {
    for v in &mut views {
        let items = &mut v.sketch.items;
        if v.id.starts_with("drift-") {
            // The drift's width reads in its label: its dimension line lies
            // on the labels around it.
            let mut width = String::new();
            items.retain(|i| match i {
                Item::Dim { id, text, .. } if id.starts_with("dw-") => {
                    width.clone_from(text);
                    false
                }
                Item::Dim { id, .. } => !(id.starts_with("ll-") || id.starts_with("lu-")),
                _ => true,
            });
            for i in items {
                if let Item::Label { id, text, .. } = i
                    && id.starts_with("dl-")
                {
                    *text = format!("{text} over {width}");
                }
            }
        }
    }
    views
}

/// The values other sheets read (a line with a concept), for one page. A
/// value two blocks or two directions have says which one it is.
fn key_lines(pods: &[SheetPod]) -> Vec<(String, String)> {
    let lines = || pods.iter().flat_map(|p| p.lines.iter().map(move |l| (p, l)));
    let shared = lines().any(|(_, l)| l.concept.is_some());
    let picked: Vec<_> = lines().filter(|(_, l)| if shared { l.concept.is_some() } else { l.value.is_some() || l.text.is_some() }).collect();
    let name = |l: &SheetLine| if l.symbol.is_empty() { l.label.clone() } else { format!("{}, {}", l.label, l.symbol) };
    picked
        .iter()
        .map(|(p, l)| {
            let n = name(l);
            let twice = picked.iter().filter(|(_, x)| name(x) == n).count() > 1;
            (if twice { format!("{n} ({})", which(&p.title)) } else { n }, l.display())
        })
        .collect()
}

/// "Main: pressures on each face, wind north-south" → "Main, wind
/// north-south"; "Main: components and cladding" → "Main".
fn which(title: &str) -> String {
    match title.split_once(": ") {
        Some((block, what)) => match what.rsplit_once(", ") {
            Some((_, side)) => format!("{block}, {side}"),
            None => block.to_string(),
        },
        None => title.to_string(),
    }
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

/// One step per thing the frame worked. A step that made a line of the
/// sheet takes the line's name and pod; one on the way to a line (a table
/// factor, Kz) keeps its provision's title and sits in the pod it was worked
/// for ([`Frame::at`]), or with the next step that made a line.
fn steps(pods: &[SheetPod], worked: Vec<Worked>) -> Work {
    // Two lines can hold the same symbol and value (Kd for the frame and for
    // cladding): each step names one, the next names the other.
    let mut named = std::collections::HashSet::new();
    let mut line_of = |w: &Worked| {
        let mut hit = |p: &SheetPod| {
            let fits = |l: &&SheetLine| !l.symbol.is_empty() && l.symbol == w.symbol && l.value.is_some_and(|v| same(v, w.value));
            let l = p.lines.iter().filter(fits).find(|l| !named.contains(&l.key)).or_else(|| p.lines.iter().find(fits))?;
            named.insert(l.key.clone());
            Some(l.clone())
        };
        let own = pods.iter().position(|p| p.title == w.pod);
        // The pod it was worked for first; its values may show on another.
        own.and_then(|k| Some((k, hit(&pods[k])?)))
            .or_else(|| pods.iter().enumerate().find_map(|(k, p)| Some((k, hit(p)?))))
            .map(|(k, l)| (k, Some(l)))
            .or(own.map(|k| (k, None)))
    };
    let hits: Vec<_> = worked.iter().map(&mut line_of).collect();
    let mut placed: Vec<(usize, WorkStep)> = Vec::new();
    for (k, w) in worked.iter().enumerate() {
        let pod = hits[k..].iter().flatten().next().map(|h| h.0).unwrap_or(pods.len());
        let line = hits[k].as_ref().and_then(|h| h.1.as_ref());
        let title = line.map(|l| l.label.clone()).unwrap_or_else(|| w.title.clone());
        let unit = line.map(|l| l.unit.clone()).unwrap_or_default();
        placed.push((
            pod,
            WorkStep {
                title: if title.is_empty() { w.symbol.clone() } else { title },
                formula: w.formula.clone(),
                subst: w.subst.clone(),
                result: format!("{} = {} {unit}", w.symbol, ses_calc::page_sheet::fmt_num(w.value)).trim_end().to_string(),
                refs: vec![if w.title.is_empty() { w.cite.label() } else { format!("{} — {}", w.cite.label(), w.title) }],
                ..Default::default()
            },
        ));
    }
    placed.sort_by_key(|(p, _)| *p);
    // The same arithmetic worked twice for one pod is shown once.
    let mut seen = std::collections::HashSet::new();
    placed.retain(|(p, s)| seen.insert((*p, s.formula.clone(), s.subst.clone(), s.result.clone())));
    let mut out = Work::default();
    let (mut group, mut g, mut n) = (usize::MAX, 0, 0);
    for (p, mut s) in placed {
        if p != group {
            (group, g, n) = (p, g + 1, 0);
        }
        n += 1;
        s.n = format!("{g}.{n}");
        s.group = pods.get(p).map(|x| x.title.clone()).unwrap_or_else(|| "Other code values read".into());
        out.steps.push(s);
    }
    out
}

/// A sheet shows arithmetic of its own beside the library's formulas (a
/// level's share of V, 0.7E): kept with the rest, in the same order.
pub(crate) fn hand(frame: &Frame, loc: &str, symbol: &str, formula: &str, subst: String, value: f64) {
    hand_titled(frame, loc, "", symbol, formula, subst, value);
}

/// [`hand`] with the step's own title, for a number that is not a line.
pub(crate) fn hand_titled(frame: &Frame, loc: &str, title: &str, symbol: &str, formula: &str, subst: String, value: f64) {
    if value.is_finite()
        && !subst.contains("NaN")
        && let Some(cite) = frame.cite("ASCE 7", loc)
    {
        frame.note(|| Worked { cite, title: title.into(), symbol: symbol.into(), formula: formula.into(), subst, value, pod: String::new() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_sheet_keeps_nothing_and_a_traced_one_shows_the_library_formula() {
        let mut c = DesignCriteria::default();
        c.snow.ground_snow_psf = 50.0;
        assert!(c.frame().worked().is_empty());
        let w = criteria_work(crate::SNOW_ID, &c).unwrap().unwrap();
        let pf = w.work.steps.iter().find(|s| s.formula.starts_with("pf = ")).expect("pf is worked");
        assert!(pf.subst.contains("50"), "{pf:?}");
        assert!(pf.refs[0].starts_with("ASCE 7-"), "{pf:?}");
        assert!(criteria_work("wood.beam", &c).is_none());
    }
}
