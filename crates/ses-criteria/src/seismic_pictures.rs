//! The seismic sheet's pictures beside its worked steps (ADR 0078, 0149):
//! the design spectrum the ground motion makes, the wall system, the weights,
//! the free body of the level forces on their base shear, and the forces the
//! diaphragms are designed for.

use ses_calc::fbd::{FreeBody, Role, Units};
use ses_calc::page_sheet::fmt_num as n;
use ses_calc::sketch::{Fill, Item, Sketch, Stroke, View};
use ses_calc::work::{CheckRow, SecondLook, StepTable, Work};

use crate::seismic_building::{Level, SeismicBuildingSheet, line};
use crate::site::DesignCriteria;

pub(crate) struct StepPictures {
    system: View,
    spectrum: Option<View>,
    weights: Option<View>,
    diaphragms: Option<View>,
    elf: Option<FreeBody>,
    simple: Option<FreeBody>,
    design: Option<FreeBody>,
    /// The sheet's results without its steps (ADR 0148).
    results: Work,
}

fn label(id: &str, at: [f64; 2], text: String) -> Item {
    Item::Label { id: id.into(), at, text, input: None }
}

fn view(id: &str, title: &str, items: Vec<Item>) -> View {
    View { id: id.into(), title: title.into(), sketch: Sketch { items, ..Default::default() } }
}

impl StepPictures {
    pub(crate) fn of(c: &DesignCriteria, s: &SeismicBuildingSheet) -> Self {
        let v = |k: &str| line(s, &format!("seismic_building/{k}")).and_then(|l| l.value);
        let level = |i: usize, k: &str| v(&format!("level/{}/{k}", i + 1)).unwrap_or(0.0);
        let body = |id: &str, title: &str, k: &str| {
            let f: Vec<f64> = (0..s.levels.len()).map(|i| level(i, k)).collect();
            (!f.is_empty()).then(|| stick(id, title, &s.levels, &f))
        };
        Self {
            system: system(v("r"), v("omega0"), v("cd")),
            spectrum: c.motion().values.map(|m| spectrum(m.sds, m.sd1, v("t"))),
            weights: (!s.levels.is_empty()).then(|| weights(&s.levels, v("w").unwrap_or(0.0))),
            diaphragms: (!s.diaphragms.is_empty()).then(|| diaphragms(s)),
            elf: body("seismic-elf-body", "Free body, equivalent lateral forces", "fx_elf"),
            simple: body("seismic-simple-body", "Free body, simplified forces", "fx_simple"),
            design: body("seismic-design-body", "Free body, design forces", "fx"),
            results: Work {
                key: key(s),
                basis: basis(c, s),
                checks: height_check(c, s).into_iter().collect(),
                passes_on: passes_on(s),
                diagram: c.motion().values.filter(|_| !s.levels.is_empty()).map(|m| spectrum(m.sds, m.sd1, v("t"))),
                second: second(c, s),
                ..Default::default()
            },
        }
    }

    /// Each step gets the picture of the pod it was worked for.
    pub(crate) fn beside(&self, work: &mut Work) {
        let steps: Vec<_> = work.steps.iter().enumerate().map(|(k, s)| (s.number(k), s.group.clone(), s.formula.clone())).collect();
        for (at, group, formula) in steps {
            // Period and Cs read the spectrum; the level forces read the body.
            let of_spectrum = group.starts_with("Ground") || group.starts_with("Equivalent") && ["T ", "Ct", "x ", "Cs", "k "].iter().any(|p| formula.starts_with(p));
            let picture = if group.starts_with("Seismic weight") {
                self.weights.clone()
            } else if group.starts_with("Diaphragm") {
                self.diaphragms.clone()
            } else if of_spectrum {
                self.spectrum.clone()
            } else {
                None
            };
            let body = match group.split_whitespace().next() {
                Some("Equivalent") => &self.elf,
                Some("Simplified") => &self.simple,
                Some("Design") => &self.design,
                _ => &None,
            };
            match (picture, body) {
                (Some(p), _) => work.add_view(&at, p),
                (None, Some(b)) => work.add_body(&at, b.clone()),
                (None, None) => work.add_view(&at, self.system.clone()),
            }
        }
        let r = self.results.clone();
        (work.key, work.basis, work.checks, work.passes_on, work.diagram, work.second) = (r.key, r.basis, r.checks, r.passes_on, r.diagram, r.second);
        // One page prints the first picture: the forces, not the system.
        if let Some(k) = work.figures.iter().position(|f| f.view.id == "seismic-diaphragms") {
            let forces = work.figures.remove(k);
            work.figures.insert(0, forces);
        }
    }
}

fn key(s: &SeismicBuildingSheet) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut put = |k: &str, name: &str| {
        if let Some(l) = line(s, &format!("seismic_building/{k}")) {
            out.push((name.to_string(), l.display()));
        }
    };
    put("system", "Seismic force-resisting system");
    put("sds", "Design short-period acceleration, SDS");
    put("sdc", "Seismic design category");
    put("r", "Response modification coefficient, R");
    put("cs", "Seismic response coefficient, Cs");
    put("rho", "Redundancy factor, ρ");
    put("w", "Effective seismic weight, W");
    put("v", "Design base shear, V");
    put("v_asd", "Base shear for ASD, 0.7 ρ V");
    out
}

fn basis(c: &DesignCriteria, s: &SeismicBuildingSheet) -> Vec<String> {
    let frame = c.frame();
    let asce = frame.edition_id("ASCE 7");
    let mut out = vec![frame.edition_id("IBC")];
    if s.levels.is_empty() {
        out.push(format!("{asce} Chapter 12"));
    } else {
        out.push(format!("{asce}, {}", if s.procedure.starts_with("Simplified") { "12.14 (simplified procedure)" } else { "12.8 (equivalent lateral force)" }));
    }
    if frame.utah {
        out.push("Utah amendments (15A-3), snow in the seismic weight".into());
    }
    out
}

/// The building's height against the system's limit (Table 12.2-1).
fn height_check(c: &DesignCriteria, s: &SeismicBuildingSheet) -> Option<CheckRow> {
    let frame = c.frame();
    let limit = crate::building_criteria::system_factors(c, &frame, &c.seismic_system())?.height_limit_ft?.filter(|h| *h > 0.0)?;
    let hn = s.levels.last()?.elevation_ft;
    Some(CheckRow {
        label: "Height of the seismic force-resisting system".into(),
        demand_sym: "hn".into(),
        demand: hn,
        capacity_sym: "limit".into(),
        capacity: limit,
        unit: "ft".into(),
        ratio: hn / limit,
        at: format!("SDC {}", c.motion().values?.sdc),
        code: format!("{} Table 12.2-1", frame.edition_id("ASCE 7")),
    })
}

/// What the diaphragm and shear wall sheets take from here.
fn passes_on(s: &SeismicBuildingSheet) -> Option<StepTable> {
    (!s.diaphragms.is_empty()).then(|| StepTable {
        steps: Vec::new(),
        title: "Seismic forces, E at strength level, ρ not included".into(),
        head: ["Diaphragm", "Height, ft", "Fx to the shear walls, kips", "Fx/wpx", "Fpx for the diaphragm, kips", "Cp = Fpx/wpx"].map(String::from).to_vec(),
        rows: s
            .diaphragms
            .iter()
            .enumerate()
            .map(|(i, d)| vec![if d.name.is_empty() { format!("Level {}", i + 1) } else { d.name.clone() }, n(d.elevation_ft), n(d.fx_kips), n(d.cx), n(d.fpx_kips), n(d.cpx)])
            .collect(),
    })
}

/// The same numbers by another road: the weight summed by component over the
/// whole house, the shear read off the spectrum, and the level forces added up.
fn second(c: &DesignCriteria, s: &SeismicBuildingSheet) -> Vec<SecondLook> {
    let v = |k: &str| line(s, &format!("seismic_building/{k}")).and_then(|l| l.value);
    let (Some(m), Some(w), Some(shear), Some(r)) = (c.motion().values, v("w"), v("v"), v("r")) else { return Vec::new() };
    let look = |what: &str, by: &str, sheet: f64, again: f64| SecondLook { what: what.into(), by: by.into(), sheet, again, unit: "kips".into(), within: 1e-6 };
    let mut out = Vec::new();
    let by_part: f64 = if s.items.is_empty() {
        s.pieces.iter().filter(|p| p.in_w).map(|p| p.psf * p.area_ft2).sum()
    } else {
        // Dead load, snow, partitions and storage each over all their areas.
        let over = |f: fn(&crate::ItemWeight) -> f64| s.items.iter().filter(|i| i.in_w).map(|i| f(i) * i.area_ft2).sum::<f64>();
        over(|i| i.dead_psf) + over(|i| i.snow_psf) + over(|i| i.partition_psf) + over(|i| i.storage_psf)
    };
    out.push(look("Effective seismic weight W", "each kind of load over the whole building", w, by_part / 1000.0));
    out.push(look("Sum of the level forces", "added up against the base shear", shear, s.levels.iter().map(|l| l.force_kips).sum()));
    if s.procedure.starts_with("Equivalent")
        && v("t").is_some_and(|t| t <= m.sd1 / m.sds)
    {
        let ie = c.site.risk_category.seismic_importance();
        let s1_floor = if m.s1 >= 0.6 { 0.5 * m.s1 * ie / r } else { 0.0 };
        let sa = m.sds * ie / r;
        out.push(look("Base shear V", "plateau of the design spectrum on the whole weight", shear, sa.max(s1_floor).max(0.044 * m.sds * ie).max(0.01) * w));
    }
    out
}

/// A panel pushed at its top: the system that takes the shear, by its factors.
fn system(r: Option<f64>, om: Option<f64>, cd: Option<f64>) -> View {
    let mut items = vec![
        Item::Line { a: [-4.0, 0.0], b: [14.0, 0.0], stroke: Stroke::Ground },
        Item::Region { id: "panel".into(), points: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 9.0], [0.0, 9.0]], fill: Fill::Structure },
        Item::Arrow { id: "push".into(), at: [0.0, 9.0], dir: [1.0, 0.0], text: "V".into(), input: None },
    ];
    for (i, (sym, v)) in [("R", r), ("Ω0", om), ("Cd", cd)].into_iter().enumerate() {
        if let Some(v) = v {
            items.push(label(&format!("sys-{i}"), [5.0, 6.8 - 2.2 * i as f64], format!("{sym} = {}", n(v))));
        }
    }
    view("seismic-system", "Seismic force-resisting system", items)
}

/// The two-period design spectrum with the building's period on it. Across:
/// 10 units a second. Up: SDS is 8 units.
fn spectrum(sds: f64, sd1: f64, t: Option<f64>) -> View {
    let ts = sd1 / sds;
    let end = (2.5 * ts).max(1.4).max(t.unwrap_or(0.0) * 1.3);
    let k = 20.0 / end;
    let sa = |t: f64| {
        let t0 = 0.2 * ts;
        8.0 * if t < t0 { 0.4 + 0.6 * t / t0 } else if t <= ts { 1.0 } else { ts / t }
    };
    let mut at = vec![0.0, 0.2 * ts, ts];
    at.extend((1..=24).map(|i| ts + (end - ts) * i as f64 / 24.0));
    let mut items = vec![
        Item::Line { a: [0.0, 0.0], b: [21.0, 0.0], stroke: Stroke::Outline },
        Item::Line { a: [0.0, 0.0], b: [0.0, 9.5], stroke: Stroke::Outline },
    ];
    for w in at.windows(2) {
        items.push(Item::Line { a: [w[0] * k, sa(w[0])], b: [w[1] * k, sa(w[1])], stroke: Stroke::Tie });
    }
    items.push(Item::Line { a: [ts * k, 0.0], b: [ts * k, 8.0], stroke: Stroke::Hidden });
    items.push(label("sds", [ts * k + 3.5, 8.8], format!("SDS = {} g", n(sds))));
    items.push(label("ts", [ts * k, -1.4], format!("TS = {} s", n(ts))));
    items.push(label("axis", [18.5, 1.2], "period T".into()));
    if let Some(t) = t.filter(|t| *t > 0.0) {
        items.push(Item::Line { a: [t * k, 0.0], b: [t * k, sa(t)], stroke: Stroke::Strut });
        items.push(label("t", [t * k, -3.2], format!("Ta = {} s", n(t))));
    }
    view("seismic-spectrum", "Design response spectrum", items)
}

fn frame_lines(levels: impl Iterator<Item = f64> + Clone) -> Vec<Item> {
    let top = levels.clone().fold(1.0, f64::max);
    let mut items = vec![
        Item::Line { a: [-3.0, 0.0], b: [33.0, 0.0], stroke: Stroke::Ground },
        Item::Line { a: [0.0, 0.0], b: [0.0, top], stroke: Stroke::Outline },
        Item::Line { a: [30.0, 0.0], b: [30.0, top], stroke: Stroke::Outline },
    ];
    items.extend(levels.map(|h| Item::Line { a: [0.0, h], b: [30.0, h], stroke: Stroke::Outline }));
    items
}

fn weights(levels: &[Level], w: f64) -> View {
    let mut items = frame_lines(levels.iter().map(|l| l.elevation_ft));
    for (i, l) in levels.iter().enumerate() {
        items.push(Item::Arrow { id: format!("w-{i}"), at: [15.0, l.elevation_ft], dir: [0.0, -1.0], text: format!("w{} = {} k", i + 1, n(l.weight_kips)), input: None });
    }
    items.push(label("sum", [15.0, -2.0], format!("W = {} k", n(w))));
    view("seismic-weights", "Effective seismic weight by level", items)
}

/// The levels with each one's diaphragm forces, spread along its line.
fn diaphragms(s: &SeismicBuildingSheet) -> View {
    let mut items = frame_lines(s.levels.iter().map(|l| l.elevation_ft));
    let mut above = 0;
    for (i, d) in s.diaphragms.iter().enumerate() {
        above = if i > 0 && (s.diaphragms[i - 1].elevation_ft - d.elevation_ft).abs() < 0.01 { above + 1 } else { 0 };
        let name = if d.name.is_empty() { "Fpx".to_string() } else { d.name.clone() };
        items.push(label(&format!("fpx-{i}"), [15.0, d.elevation_ft + 1.4 + 2.4 * above as f64], format!("{name}: {} k", n(d.fpx_kips))));
    }
    view("seismic-diaphragms", "Diaphragm design forces Fpx", items)
}

/// The building as a cantilever: a force at each level, held at the base.
fn stick(id: &str, title: &str, levels: &[Level], forces: &[f64]) -> FreeBody {
    let mut b = FreeBody::new(id, title).units(Units::kip_ft());
    b.node("B", [0.0, 0.0]);
    let mut below = "B".to_string();
    for (i, (l, f)) in levels.iter().zip(forces).enumerate() {
        let node = b.node(format!("L{}", i + 1), [0.0, l.elevation_ft]);
        b.member(format!("m{}", i + 1), &below, &node, 0.6, Fill::Structure);
        b.force(&node, [*f, 0.0], if l.name.is_empty() { format!("Level {}", i + 1) } else { l.name.clone() }, Role::Applied);
        b.tag(&format!("F{}", i + 1));
        below = node;
    }
    b.fix("B");
    b.balanced()
}
