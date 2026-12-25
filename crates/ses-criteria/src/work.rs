//! A criteria sheet's worked steps (ADR 0132).
//!
//! A criteria sheet is lines in pods. What stands behind a line is a formula
//! or a table row of the code library, which the [`Frame`] evaluated. A
//! traced frame keeps each one as it ran, so the sheet's steps are the
//! library's own formulas with the numbers they were given. Nothing here is
//! typed a second time, and a step cannot differ from the sheet: it is what
//! the sheet ran.

use ses_calc::sketch::{Item, View};
use ses_calc::work::{CheckRow, SUMMARY_KEY_ROWS, SecondLook, StepTable, Work, WorkStep};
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
    // Pictures for a pod's steps, by the pod's title.
    let mut figures: Vec<(String, View)> = Vec::new();
    // Wind: its own short list, checks and second looks.
    let mut key = None;
    let mut settled = Work::default();
    // Seismic: its own pictures and results.
    let mut seismic = None;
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
                    &["Component", "Level", "Height, ft", "psf", "Area, ft²", "Weight, kips"],
                    pieces
                        .iter()
                        .map(|p| {
                            let level = s
                                .items
                                .iter()
                                .find(|r| p.id.strip_prefix("story/") == Some(r.id.as_str()))
                                .and_then(|r| c.seismic_building.levels.iter().find(|l| l.id == r.level))
                                .map(|l| l.name.clone())
                                .or_else(|| s.levels.iter().position(|l| p.elevation_ft == Some(l.elevation_ft)).map(|i| format!("Level {}", i + 1)))
                                .unwrap_or_default();
                            vec![p.name.clone(), level, p.elevation_ft.map(n).unwrap_or_else(|| "—".into()), n(p.psf), n(p.area_ft2), n(p.psf * p.area_ft2 / 1000.0)]
                        })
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
            if !s.diaphragms.is_empty() {
                out.tables.push(table(
                    "Diaphragm design forces",
                    &["Diaphragm", "Height, ft", "Weight wpx, kips", "Fx to walls, kips", "Fx/wpx", "Fpx, kips", "Cp = Fpx/wpx", "Set by"],
                    s.diaphragms
                        .iter()
                        .map(|d| vec![d.name.clone(), n(d.elevation_ft), n(d.wpx_kips), n(d.fx_kips), n(d.cx), n(d.fpx_kips), n(d.cpx), d.governs.clone()])
                        .collect(),
                ));
            }
            seismic = Some(crate::seismic_pictures::StepPictures::of(c, &s));
            out.pods = s.pods;
            out.views = own_items(s.views);
            out.notes = s.notes;
            Ok(())
        }
        crate::WIND_BUILDING_ID => {
            let s = crate::wind_building(c, &frame);
            figures = crate::wind_views::building_pictures(c, &s, &c.frame());
            key = Some(crate::wind_views::building_key(c, &s));
            let plain = c.frame();
            settled = Work {
                basis: crate::wind_audit::basis(&plain, "Ch. 26 to 28"),
                checks: crate::wind_audit::building_checks(c, &s, &plain),
                passes_on: crate::wind_views::building_table(c, &s),
                diagram: own_items(s.views.clone()).into_iter().next(),
                second: crate::wind_audit::building_second(c, &s, &plain),
                sections: crate::wind_figures::building_sections(c, &s, &plain),
                ..Default::default()
            };
            (out.pods, out.views, out.notes) = (s.pods, own_items(s.views), s.notes);
            Ok(())
        }
        crate::WIND_CC_ID => {
            let s = crate::wind_cc(c, &frame);
            figures = crate::wind_views::cc_pictures(c, &s, &c.frame());
            key = Some(crate::wind_views::cc_key(c, &s));
            out.tables.extend(crate::wind_views::cc_table(c, &s));
            let plain = c.frame();
            settled = Work {
                basis: crate::wind_audit::basis(&plain, "Ch. 26 and 30"),
                checks: crate::wind_audit::cc_checks(c, &s, &plain),
                // The one page has room for one table: the doors and windows
                // when there are any. The framing by block is in the detail.
                passes_on: crate::wind_views::components_table(c, &s).or_else(|| crate::wind_audit::cc_passes_on(c, &s)),
                diagram: s.views.first().cloned(),
                second: crate::wind_audit::cc_second(c, &s, &plain),
                sections: crate::wind_figures::cc_sections(c, &s, &plain),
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
                frame.at(&x.name);
                let picture = crate::pictures::surface_loads(&x);
                figures.push((x.name.clone(), picture));
                let k = |f: &str| format!("surface/{}/{f}", x.id);
                let typed = c.surfaces.iter().find(|t| t.id == x.id);
                if let Some(row) = typed.filter(|t| !t.live_is_entered()).and_then(|t| t.occupancy.table_row()) {
                    let _ = frame.lookup("ASCE 7", "Lo", &[row]);
                }
                let mut lines = vec![SheetLine::num(&k("dead"), "D", "Dead load", x.dead_psf, "psf", "entered")];
                if x.kind != "wall" {
                    lines.push(SheetLine::num(&k("live"), "Lo", &format!("Live load, {}", x.occupancy_label), x.live_psf, "psf", x.live_source));
                }
                for l in x.loads {
                    lines.push(SheetLine { value: l.psf, ..SheetLine::num(&k(&l.symbol), &l.symbol, &l.label, 0.0, "psf", l.source) });
                }
                if x.kind == "wall"
                    && x.dead_psf > 0.0
                    && let Some(q) = &c.motion().values
                {
                    let ie = c.site.risk_category.seismic_importance();
                    let _ = frame.eval_at("ASCE 7", "12.11.1", &[("SDS", q.sds), ("Ie", ie), ("Wp", x.dead_psf)]);
                }
                for (key, symbol, what, loc, t) in
                    [("asd", "wa", "Allowable stress total", "2.4.1", x.asd), ("strength", "wu", "Strength total", "2.3.1", x.strength)]
                {
                    let Some(t) = t else { continue };
                    hand(&frame, loc, symbol, &format!("{symbol} = {}", t.name), format!("{symbol} = {}", t.subst), t.psf);
                    lines.push(SheetLine::num(&k(key), symbol, &format!("{what}, {}", t.name), t.psf, "psf", t.cite).cite(frame.cite("ASCE 7", loc)));
                }
                out.pods.push(SheetPod { id: x.id, title: x.name, lines, notes: x.concentrated_note.into_iter().collect() });
            }
            out.notes = s.assumptions;
        }),
        _ => return None,
    };
    Some(sheet.map(|()| {
        // Worked in the order it is worked: the seismic sheet shows its design
        // forces first, but they come from the weight and the procedure.
        let mut order = out.pods.clone();
        if seismic.is_some() && order.first().is_some_and(|p| p.id == "design") {
            let design = order.remove(0);
            let at = order.iter().position(|p| p.id == "diaphragm").unwrap_or(order.len());
            order.insert(at, design);
        }
        out.work = steps(&order, frame.worked());
        out.work.key = match method {
            _ if key.is_some() => key.unwrap_or_default(),
            crate::SITE_ID => pick(&out.pods, SITE_KEY),
            crate::SNOW_ID => snow_key(&out.pods),
            crate::BUILDING_LOADS_ID => totals_key(&out.pods),
            _ => key_lines(&out.pods),
        };
        // The seismic sheet brings its own pictures (`beside`, below).
        for p in out.pods.iter().filter(|_| seismic.is_none()) {
            let own = pod_picture(p).and_then(|id| out.views.iter().find(|v| v.id == id).cloned());
            if let Some(v) = own.or_else(|| crate::pictures::of_pod(method, p, c, &frame)) {
                figures.push((p.title.clone(), v));
            }
        }
        if method == crate::SNOW_ID {
            figures.push((FLAT_ROOF.into(), crate::roof_snow::flat_view(c, &frame)));
        }
        out.work.basis = vec![c.adoption.label().to_string()];
        second_looks(method, c, &frame, &mut out);
        let wind = matches!(method, crate::WIND_BUILDING_ID | crate::WIND_CC_ID);
        if wind {
            (out.work.basis, out.work.checks, out.work.passes_on) = (settled.basis, settled.checks, settled.passes_on);
            (out.work.second, out.work.sections) = (settled.second, settled.sections);
        }
        // The second picture of the one page: the spectrum, or the deepest drift.
        let deepest = out
            .pods
            .iter()
            // Of two alike, the first.
            .rev()
            .filter(|p| p.id.starts_with("step-"))
            .filter_map(|p| Some((p, p.lines.iter().find(|l| l.key.ends_with("/pd"))?.value?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .and_then(|(p, _)| pod_picture(p));
        let lead = |v: &View| v.id == "design-spectrum" || deepest.as_deref() == Some(v.id.as_str());
        out.work.diagram = if wind { settled.diagram } else { figures.iter().map(|(_, v)| v).find(|v| lead(v)).cloned() };
        for (title, v) in figures {
            let of: Vec<&str> = out.work.steps.iter().filter(|s| s.group == title).map(|s| s.n.as_str()).collect();
            if !of.is_empty() {
                // Shared when two pods show the same picture.
                for n in of.into_iter().map(str::to_string).collect::<Vec<_>>() {
                    out.work.add_view(&n, v.clone());
                }
            }
        }
        if let Some(p) = seismic {
            p.beside(&mut out.work);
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

/// The section a roof snow pod's steps work from.
fn pod_picture(p: &SheetPod) -> Option<String> {
    p.id.strip_prefix("roof-").map(|r| format!("snow-{r}")).or_else(|| p.id.strip_prefix("step-").map(|s| format!("drift-{s}")))
}

/// What a plan checker reads first on the site sheet. The mapped values the
/// design values come from are in its tables.
const SITE_KEY: &[&str] = &[
    "code/adoption",
    "snow/pg",
    "snow/w2",
    "wind/v",
    "wind/exposure",
    "seismic/site_class",
    "seismic/sds",
    "seismic/sd1",
    "seismic/sdc",
    "material/q_allow",
    "soil/frost_depth",
    "material/fc",
    "material/fy",
];

fn pick(pods: &[SheetPod], keys: &[&str]) -> Vec<(String, String)> {
    let line = |k: &&str| pods.iter().flat_map(|p| &p.lines).find(|l| l.key == **k);
    keys.iter().filter_map(line).map(|l| (named(l), l.display())).collect()
}

fn named(l: &SheetLine) -> String {
    if l.symbol.is_empty() { l.label.clone() } else { format!("{}, {}", l.label, l.symbol) }
}

/// Roof snow on one page: the flat roof value, the roof with the most of
/// each case, then the drift and the sliding load of every step there is
/// room for. Every roof is in the table beside it.
fn snow_key(pods: &[SheetPod]) -> Vec<(String, String)> {
    let get = |p: &SheetPod, end: &str| p.lines.iter().find(|l| l.key.ends_with(end)).and_then(|l| l.value);
    let psf = |v: f64| format!("{} psf", ses_calc::page_sheet::fmt_num(v));
    let mut out = pick(pods, &["snow/pf"]);
    let roofs: Vec<&SheetPod> = pods.iter().filter(|p| p.id.starts_with("roof-")).collect();
    let mut most = |label: &str, value: &dyn Fn(&SheetPod) -> Option<f64>| {
        let all: Vec<(&str, f64)> = roofs.iter().filter_map(|p| Some((p.title.as_str(), value(p)?))).collect();
        let Some(&(name, v)) = all.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else { return };
        let who = if all.len() > 1 && all.iter().all(|(_, x)| same(*x, v)) { "every roof".to_string() } else { name.to_string() };
        out.push((format!("{label} ({who})"), psf(v)));
    };
    most("Sloped roof snow, ps", &|p| get(p, "/ps"));
    most("Unbalanced, beside the ridge, leeward", &|p| {
        let of = |base: &str, more: &str| Some(get(p, base)? + get(p, more).unwrap_or(0.0));
        // A narrow roof nobody has said the framing of shows two cases.
        of("/pu_lee", "/pu_sur").into_iter().chain(of("/tr_lee", "/tr_sur")).reduce(f64::max)
    });
    let mut steps: Vec<(f64, (String, String))> = Vec::new();
    for p in pods.iter().filter(|p| p.id.starts_with("step-")) {
        if let (Some(pd), Some(w)) = (get(p, "/pd"), get(p, "/w")) {
            steps.push((pd, (format!("Drift, {}", p.title), format!("{} at the step to 0 over {} ft", psf(pd), ses_calc::page_sheet::fmt_num(w)))));
        }
        if let Some(s) = get(p, "/sliding_psf") {
            steps.push((s, (format!("Sliding, {}", p.title), psf(s))));
        }
    }
    steps.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.extend(steps.into_iter().map(|s| s.1).take(SUMMARY_KEY_ROWS - out.len()));
    out
}

/// Building loads on one page: the two totals of each surface.
fn totals_key(pods: &[SheetPod]) -> Vec<(String, String)> {
    let total = |l: &&SheetLine| l.key.ends_with("/asd") || l.key.ends_with("/strength") || l.key.ends_with("/E");
    pods.iter()
        .flat_map(|p| p.lines.iter().filter(total).map(move |l| (format!("{}: {}", p.title, l.label), l.display())))
        .take(SUMMARY_KEY_ROWS)
        .collect()
}

/// The values other sheets read (a line with a concept), for one page. A
/// value two blocks or two directions have says which one it is.
fn key_lines(pods: &[SheetPod]) -> Vec<(String, String)> {
    let lines = || pods.iter().flat_map(|p| p.lines.iter().map(move |l| (p, l)));
    let shared = lines().any(|(_, l)| l.concept.is_some());
    let picked: Vec<_> = lines().filter(|(_, l)| if shared { l.concept.is_some() } else { l.value.is_some() || l.text.is_some() }).collect();
    let name = named;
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

/// Every combination of `set` on a surface, for the step that takes the
/// largest.
fn every_row(name: &str, loc: &str, key: &str, set: ses_codes::combos::Set, pod: &SheetPod, roof: bool) -> Option<(StepTable, f64)> {
    let v = |symbol: &str| pod.lines.iter().filter(|l| l.symbol == symbol).filter_map(|l| l.value).fold(0.0, f64::max);
    // An ordinary roof's live load is its Lr.
    let (live, lr) = if roof { (0.0, v("Lr").max(v("Lo"))) } else { (v("Lo"), v("Lr")) };
    let mut most = 0.0_f64;
    let rows = ses_codes::combos::combos(key, set)
        .ok()?
        .iter()
        .filter(|c| c.gravity())
        .map(|c| {
            let psf = c.d * v("D") + c.l * live + c.lr * lr + c.s * v("S") + c.r * v("R");
            most = most.max(psf);
            vec![c.cite.clone(), c.name(), ses_calc::page_sheet::fmt_num(psf)]
        })
        .collect();
    Some((table(&format!("{name}: every gravity row of {loc}"), &["Row", "Combination", "Total, psf"], rows), most))
}

/// Numbers found again another way, for the electronic audit (ADR 0148),
/// and what the sheet hands to the member sheets.
fn second_looks(method: &str, c: &DesignCriteria, frame: &Frame, out: &mut CriteriaWork) {
    let value = |key: &str| out.pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key).and_then(|l| l.value);
    let mut second = Vec::new();
    let mut look = |what: String, by: &str, sheet: Option<f64>, again: f64, unit: &str, within: f64| {
        if let Some(sheet) = sheet {
            second.push(SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within });
        }
    };
    match method {
        crate::SITE_ID => {
            if let Some(s) = &c.motion().values {
                // SDS typed without SMS: SMS was worked back from it, so
                // two thirds of it would only repeat what was typed.
                let typed = c.seismic.as_ref().and_then(|s| s.typed).unwrap_or_default();
                if typed.sds.is_none() || typed.sms.is_some() {
                    look("SDS".into(), "2/3 of SMS", value("seismic/sds"), s.sms / 1.5, "g", 0.01);
                }
                if typed.sd1.is_none() || typed.sm1.is_some() {
                    look("SD1".into(), "2/3 of SM1", value("seismic/sd1"), s.sm1 / 1.5, "g", 0.01);
                }
            }
            // Ke takes the air as one temperature; the standard atmosphere
            // cools with height, so the two part slowly (4% at 5,500 ft).
            let zg = c.site.elevation_ft.unwrap_or(0.0);
            let density = (1.0 - 6.8756e-6 * zg).powf(4.2559);
            look("Ke".into(), "air density of the standard atmosphere", value("wind/ke"), density, "", 0.08);
        }
        crate::BUILDING_CRITERIA_ID => {
            if let (Some(hn), Some(limit)) = (value("building/hn"), value("building/height_limit").filter(|l| *l > 0.0)) {
                out.work.checks.push(CheckRow {
                    label: "Height of the seismic system".into(),
                    demand_sym: "hn".into(),
                    demand: hn,
                    capacity_sym: "limit".into(),
                    capacity: limit,
                    unit: "ft".into(),
                    ratio: hn / limit,
                    at: String::new(),
                    code: frame.cite("ASCE 7", "Table 12.2-1").map(|c| c.label()).unwrap_or_default(),
                });
            }
        }
        crate::SNOW_ID => {
            // The equations written out here, apart from the code library.
            let old = frame.defines("ASCE 7", "snow.is");
            let pg = c.snow.ground_snow_psf;
            let gamma = (0.13 * pg + 14.0).min(30.0);
            let hd = |lu: f64| match (old, c.snow.winter_wind_w2) {
                (true, _) => Some(0.43 * lu.max(20.0).cbrt() * (pg + 10.0).sqrt().sqrt() - 1.5),
                (false, Some(w2)) => Some(1.5 * ((0.74 * pg.ln() + 0.7 * lu.ln() + 1.7 * w2.ln()).exp() / gamma).sqrt()),
                _ => None,
            };
            let by = "the equation written out apart from the code library";
            for p in &out.pods {
                let of = |end: &str| p.lines.iter().find(|l| l.key.ends_with(end)).and_then(|l| l.value);
                if let (Some(ce), Some(ct), Some(cs)) = (of("/ce"), of("/ct"), of("/cs")) {
                    let is = if old { c.snow.snow_is } else { 1.0 };
                    look(format!("ps, {}", p.title), by, of("/ps"), 0.7 * ce * ct * is * pg * cs, "psf", 0.005);
                    if let (Some(sur), Some(w), Some(theta)) = (of("/pu_sur"), of("/w"), of("/theta"))
                        && let Some(hd) = hd(w)
                    {
                        look(format!("Unbalanced surcharge, {}", p.title), by, Some(sur), hd * gamma * theta.to_radians().tan().sqrt(), "psf", 0.005);
                    }
                }
            }
            for s in crate::building_steps(&c.building) {
                let title = |end: &str| {
                    out.pods.iter().filter(|p| p.id.starts_with("step-")).find(|p| p.lines.iter().any(|l| l.key == format!("step/{}/{end}", s.id)))
                };
                if let Some(p) = title("leeward_hd")
                    && let Some(again) = p.lines.iter().find(|l| l.key.ends_with("/leeward_hd")).and_then(|l| {
                        // The upper roof's length is in the line's own words.
                        let lu: f64 = l.source.split_whitespace().nth(1)?.parse().ok()?;
                        let hc = p.lines.iter().find(|l| l.key.ends_with("/hc"))?.value?;
                        Some((l.value?, hd(lu)?.min(hc)))
                    })
                {
                    look(format!("Leeward hd, {}", p.title), by, Some(again.0), again.1, "ft", 0.01);
                }
            }
        }
        crate::BUILDING_LOADS_ID => {
            use ses_codes::combos::Set;
            let key = frame.edition("ASCE 7").map(|e| e.key.clone()).unwrap_or_default();
            let mut tables = Vec::new();
            for p in &out.pods {
                let roof = c.surfaces.iter().any(|s| s.id == p.id && s.occupancy == crate::LiveLoadOccupancy::OrdinaryRoof);
                for (symbol, loc, set) in [("wa", "2.4.1", Set::Asd), ("wu", "2.3.1", Set::Strength)] {
                    let Some(l) = p.lines.iter().find(|l| l.symbol == symbol) else { continue };
                    let Some((mut t, most)) = every_row(&p.title, loc, &key, set, p, roof) else { continue };
                    let at = out.work.steps.iter().filter(|s| s.group == p.title && s.formula.starts_with(symbol));
                    t.steps = at.map(|s| s.n.clone()).collect();
                    tables.push(t);
                    look(format!("{symbol}, {}", p.title), "every gravity row worked one by one", l.value, most, "psf", 0.001);
                }
            }
            out.work.tables = tables;
            let cell = |p: &SheetPod, symbol: &str| {
                p.lines.iter().find(|l| l.symbol == symbol).and_then(|l| l.value).map_or("—".into(), ses_calc::page_sheet::fmt_num)
            };
            // An ordinary roof's live load is its Lr: once in the table.
            let once = |p: &SheetPod, s: &str| if s == "Lo" && cell(p, "Lr") != "—" { "—".to_string() } else { cell(p, s) };
            let rows = out.pods.iter().map(|p| std::iter::once(p.title.clone()).chain(["D", "Lo", "Lr", "S", "E"].map(|s| once(p, s))).collect()).collect();
            out.work.passes_on = Some(table("Unfactored loads by surface, psf", &["Surface", "D", "L", "Lr", "S", "E, out of plane"], rows));
        }
        _ => {}
    }
    out.work.second = second;
}

/// What a step on the way to a line works out, where its provision's title
/// names a whole clause.
fn plain(symbol: &str) -> Option<&'static str> {
    Some(match symbol {
        "hd[c]" => "Drift height, not over the clear height",
        "hd[w]" => "Windward drift height, 3/4 of the leeward formula",
        "w[w]" => "Windward drift width",
        "pd" => "Drift surcharge of the case that does not govern",
        "pu[w]" => "Unbalanced, windward side",
        "pu[s]" => "Unbalanced, leeward surcharge beside the ridge",
        "wu" => "Width of the surcharge from the ridge",
        "S[sl]" => "Sliding snow off the upper roof",
        "psl" => "Sliding snow that lands on the lower roof",
        "psf" => "Sliding snow over the width it covers",
        "ice" => "Ice dam load needed (1 yes, 0 no)",
        "lateral" => "Lateral bearing per foot of depth",
        _ => return None,
    })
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
        let title = line.map(|l| l.label.clone()).or_else(|| plain(&w.symbol).map(str::to_string)).unwrap_or_else(|| w.title.clone());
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
