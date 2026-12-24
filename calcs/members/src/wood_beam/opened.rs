//! The insides of the sheet's sealed steps, opened (ADR 0148): every
//! combination with its factors, each load's resultant and arm in the
//! reactions and the moment, what the shear check leaves out, every
//! adjustment factor in one table, the deflection of each case. And the
//! second look the electronic audit compares: the same beam solved again
//! by the direct stiffness method, and by adding the loads up by hand.

use ses_calc::continuous::{Piece, Point, Segment, SpanLoads, shape_grid};
use ses_calc::stiffness;
use ses_calc::work::{CheckRow, SecondLook, StepTable, WorkStep};
use ses_wood::beam::wind::{WindCheck, wind_loads};
use ses_wood::beam::{ComboCheck, MemberKind, TotalBasis, WoodBeamInput, WoodBeamResult, case_loads, entered_loads, section_of, shear_face_ft, shear_modulus};

use super::work::{n0, short};

const WIND: &str = " with wind";
const CASES: [&str; 4] = ["D", "L", "S", "Lr"];

/// A step's table before it knows its step's number.
pub struct Opened {
    pub steps: Vec<WorkStep>,
    /// (what its step's title starts with, table).
    pub tables: Vec<(String, StepTable)>,
}

/// One load of a combination on one length of the beam, factored.
struct Load {
    label: String,
    piece: Option<Piece>,
    point: Option<Point>,
}

impl Load {
    fn total(&self) -> f64 {
        self.piece.map_or(0.0, |p| p.total()) + self.point.map_or(0.0, |p| p.p)
    }

    /// Where the resultant acts, ft.
    fn at(&self) -> f64 {
        self.piece.and_then(|p| p.centroid()).or(self.point.map(|p| p.x)).unwrap_or(0.0)
    }

    /// The part of the load left of `x`.
    fn left_of(&self, x: f64) -> Option<Load> {
        let piece = self.piece.and_then(|p| p.clip(f64::NEG_INFINITY, x));
        let point = self.point.filter(|p| p.x < x);
        (piece.is_some() || point.is_some()).then(|| Load { label: self.label.clone(), piece, point })
    }

    fn how(&self) -> String {
        match (self.piece, self.point) {
            (Some(p), _) if p.is_uniform() => format!("{} plf × {} ft", d1(p.w), d3(p.x1 - p.x0)),
            (Some(p), _) => format!("({} + {})/2 plf × {} ft", d1(p.w), d1(p.w1), d3(p.x1 - p.x0)),
            (_, Some(p)) => format!("point load at {} ft", d3(p.x)),
            _ => String::new(),
        }
    }
}

fn trim(s: String) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn d1(x: f64) -> String {
    trim(format!("{x:.1}"))
}

fn d3(x: f64) -> String {
    trim(format!("{x:.3}"))
}

fn factor(k: f64) -> String {
    trim(format!("{k:.3}"))
}

fn pct(x: f64) -> String {
    if x.is_finite() { format!("{:.0}%", x * 100.0) } else { "—".into() }
}

/// Every load on the beam under the factors `k`, with the loads placed as
/// `on` says, a row a length of beam.
fn loads_under(i: &WoodBeamInput, r: &WoodBeamResult, k: &[f64; 4], on: &[[f64; 4]]) -> Vec<Load> {
    let line = &r.geometry.line;
    let entered = entered_loads(i, line);
    let segs = line.segments();
    let several = segs.len() > 1;
    let mut out = Vec::new();
    let f = |s: usize, c: usize| k[c] * on.get(s).map_or(1.0, |o| o[c]);
    let name = |label: &str, s: usize| if several { format!("{label}, {}", r.geometry.segment_name(s)) } else { label.to_string() };
    let mut band = |label: &str, seg: (usize, &Segment), pieces: [Piece; 4]| {
        let (s, sg) = seg;
        let cut: Vec<(f64, Piece)> = pieces.iter().enumerate().filter_map(|(c, p)| p.clip(sg.x0, sg.x1).map(|p| (f(s, c), p))).collect();
        let Some((_, first)) = cut.first().copied() else { return };
        let sum = |end: fn(&Piece) -> f64| cut.iter().map(|(k, p)| k * end(p)).sum::<f64>();
        let p = Piece::tapered(first.x0, first.x1, sum(|p| p.w), sum(|p| p.w1));
        if p.w != 0.0 || p.w1 != 0.0 {
            out.push(Load { label: name(label, s), piece: Some(p), point: None });
        }
    };
    for (s, sg) in segs.iter().enumerate() {
        if i.self_weight {
            let w = [r.section.weight_plf, 0.0, 0.0, 0.0];
            band("Self-weight", (s, sg), w.map(|w| Piece::uniform(line.start, line.end, w)));
        }
        for b in &entered.bands {
            band(&b.label, (s, sg), [0, 1, 2, 3].map(|c| b.piece(c)));
        }
    }
    let last = segs.len().saturating_sub(1);
    for p in &entered.points {
        // A point on a support goes with the length to its right, as the
        // check places it.
        let Some(s) = segs.iter().position(|g| p.x_ft >= g.x0 - 1e-9 && p.x_ft < g.x1 - 1e-9).or((!segs.is_empty()).then_some(last)) else { continue };
        let v: f64 = (0..4).map(|c| f(s, c) * p.p[c]).sum();
        if v != 0.0 {
            out.push(Load { label: name(&p.label, s), piece: None, point: Some(Point { x: p.x_ft, p: v }) });
        }
    }
    out
}

fn table(title: &str, head: &[&str], rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: Vec::new(), title: title.into(), head: head.iter().map(|s| s.to_string()).collect(), rows }
}

/// The worst combination in bending and in shear.
fn governing(r: &WoodBeamResult) -> Option<(&ComboCheck, &ComboCheck)> {
    let m = r.combos.iter().find(|c| c.name == r.governing_combo)?;
    let v = r.combos.iter().max_by(|a, b| a.shear_ratio.total_cmp(&b.shear_ratio))?;
    Some((m, v))
}

/// The loads the shear check counts on a simple span (NDS 3.4.3.1(a)).
fn shear_loads(i: &WoodBeamInput, r: &WoodBeamResult, c: &ComboCheck) -> Vec<Load> {
    let line = &r.geometry.line;
    let all = loads_under(i, r, &c.k, &c.on_v);
    if !i.shear_at_d {
        return all;
    }
    let (face, d) = (shear_face_ft(&r.geometry), r.section.d / 12.0);
    let a = face + d;
    all.into_iter()
        .filter_map(|l| {
            let piece = l.piece.and_then(|p| p.clip(line.start + a, line.end - a));
            let point = l.point.and_then(|p| {
                let part = ((line.to_support(p.x) - face) / d).clamp(0.0, 1.0);
                (part > 1e-9).then_some(Point { x: p.x, p: p.p * part })
            });
            (piece.is_some() || point.is_some()).then_some(Load { piece, point, ..l })
        })
        .collect()
}

/// The reactions of a simple span under `loads`: moments about each end.
fn ends(loads: &[Load], l: f64, start: f64) -> (f64, f64) {
    let b: f64 = loads.iter().map(|x| x.total() * (x.at() - start) / l).sum();
    (loads.iter().map(Load::total).sum::<f64>() - b, b)
}

/// The steps and tables that open the sealed ones.
pub fn opened(i: &WoodBeamInput, r: &WoodBeamResult) -> Opened {
    let mut steps = Vec::new();
    let mut tables: Vec<(String, StepTable)> = Vec::new();
    let g = &r.geometry;
    let line = &g.line;
    let Some((cb, cv)) = governing(r) else { return Opened { steps, tables } };

    // Every combination, not only the two that govern.
    let title = "Every load combination";
    let edition = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    steps.push(WorkStep {
        refs: vec![format!("{edition} 2.4.1"), "NDS 2024 Table 2.3.2".into()],
        ..WorkStep::new(
            title,
            "fb/Fb′ = M / (S·Fb′);  fv/Fv′ = 3V / (2·b·d·Fv′), with the CD of each combination's shortest load",
            &format!("{} combinations of {edition}, each worked in full in the table", r.combos.len()),
            &format!("bending: {} governs at {};  shear: {} governs at {}", cb.name, pct(cb.bending_ratio), cv.name, pct(cv.shear_ratio)),
        )
    });
    let rows = r
        .combos
        .iter()
        .map(|c| {
            vec![
                format!("{}{}", c.name, match (c.name == cb.name, c.name == cv.name) {
                    (true, true) => " (governs M, V)",
                    (true, _) => " (governs M)",
                    (_, true) => " (governs V)",
                    _ => "",
                }),
                (0..4).filter(|k| c.k[*k] != 0.0).map(|k| format!("{} {}", factor(c.k[k]), CASES[k])).collect::<Vec<_>>().join(" + "),
                factor(c.cd),
                n0(c.m),
                n0(c.fb_actual),
                n0(c.fb_adj),
                pct(c.bending_ratio),
                n0(c.v_design),
                n0(c.fv_actual),
                n0(c.fv_adj),
                pct(c.shear_ratio),
            ]
        })
        .collect();
    let head = ["Combination", "Factors", "CD", "M, ft·lb", "fb, psi", "Fb′, psi", "fb/Fb′", "V, lb", "fv, psi", "Fv′, psi", "fv/Fv′"];
    tables.push((title.into(), table("Every ASD combination", &head, rows)));

    // The reactions, load by load.
    let under = loads_under(i, r, &cb.k, &cb.on);
    let simple = !g.is_continuous();
    let mut head = vec!["Load", "w × length", "W, lb", "Acts at, ft"];
    if simple {
        head.extend(["To A, lb", "To B, lb"]);
    }
    let mut rows: Vec<Vec<String>> = under
        .iter()
        .map(|x| {
            let mut row = vec![x.label.clone(), x.how(), n0(x.total()), d3(x.at())];
            if simple {
                let (a, b) = ends(std::slice::from_ref(x), line.length(), line.start);
                row.extend([n0(a), n0(b)]);
            }
            row
        })
        .collect();
    let mut sum = vec!["Sum".to_string(), String::new(), n0(under.iter().map(Load::total).sum()), String::new()];
    if simple {
        let (a, b) = ends(&under, line.length(), line.start);
        sum.extend([n0(a), n0(b)]);
    }
    rows.push(sum);
    tables.push(("Reactions,".into(), table(&format!("Each load under {}, factored", cb.name), &head, rows)));

    // The largest moment, from everything left of it.
    let x = cb.x_m;
    let left: Vec<Load> = under.iter().filter_map(|l| l.left_of(x)).collect();
    let up: Vec<(usize, f64, f64)> = line.supports.iter().zip(&cb.r).enumerate().filter(|(_, (s, _))| **s < x - 1e-9).map(|(k, (s, r))| (k, *s, *r)).collect();
    let down: f64 = left.iter().map(|l| l.total() * (x - l.at())).sum();
    let lift: f64 = up.iter().map(|(_, s, r)| r * (x - s)).sum();
    let mut rows: Vec<Vec<String>> = up
        .iter()
        .map(|(k, s, r)| vec![format!("Reaction at {} (up)", g.names[*k]), String::new(), n0(*r), d3(x - s), n0(r * (x - s))])
        .collect();
    rows.extend(left.iter().map(|l| vec![l.label.clone(), l.how(), n0(-l.total()), d3(x - l.at()), n0(-l.total() * (x - l.at()))]));
    rows.push(vec!["Sum".into(), String::new(), n0(up.iter().map(|u| u.2).sum::<f64>() - left.iter().map(Load::total).sum::<f64>()), String::new(), n0(lift - down)]);
    let title = format!("Moment, {}", cb.name);
    let terms = |v: Vec<String>| if v.is_empty() { "0".to_string() } else { v.join(" + ") };
    let mark = if cb.hogging { "−" } else { "" };
    steps.push(WorkStep {
        note: if cb.hogging {
            "Over a support or on an overhang: the top edge is in tension.".into()
        } else {
            "The shear changes sign here, so the moment is at its largest. Cut the beam at this point and take moments of everything to the left.".into()
        },
        ..WorkStep::new(
            &title,
            "M = Σ R·(x − x_R) − Σ W·(x − x̄), for what is left of x",
            &format!("x = {} ft;  up = {} = {} ft·lb;  down = {} ft·lb", d3(x), terms(up.iter().map(|(_, s, r)| format!("{} × {}", d1(*r), d3(x - s))).collect()), d1(lift), d1(down)),
            &format!("M = {mark}{} ft·lb", n0(cb.m)),
        )
    });
    tables.push((title, table(&format!("Everything left of x = {} ft", d3(x)), &["Load", "w × length", "Force, lb", "Arm to x, ft", "Moment, ft·lb"], rows)));

    // The design shear of a simple span, from what the check counts.
    if simple {
        let loads = shear_loads(i, r, cv);
        let (a, b) = ends(&loads, line.length(), line.start);
        let title = format!("Design shear, {}", cv.name);
        let (face, d) = (shear_face_ft(g), r.section.d);
        steps.push(WorkStep {
            refs: vec!["NDS 2024 3.4.3".into()],
            note: if i.shear_at_d {
                "Uniform load closer than x_d to a reaction is left out. A point load closer than d to the face counts at x/d of its size.".into()
            } else {
                "Every load is counted, and the shear is taken at the support.".into()
            },
            ..WorkStep::new(
                &title,
                "V_A = Σ W·(L − x̄) / L;  V_B = Σ W·x̄ / L;  V = the larger",
                &if i.shear_at_d { format!("x_d = face + d/12 = {} + {}/12 = {} ft", d3(face), d3(d), d3(face + d / 12.0)) } else { "x_d = 0 ft".to_string() },
                &format!("V_A = {} lb;  V_B = {} lb;  V = {} lb", n0(a), n0(b), n0(cv.v_design)),
            )
        });
        let mut rows: Vec<Vec<String>> = loads
            .iter()
            .map(|x| {
                let (a, b) = ends(std::slice::from_ref(x), line.length(), line.start);
                vec![x.label.clone(), x.how(), n0(x.total()), d3(x.at()), n0(a), n0(b)]
            })
            .collect();
        rows.push(vec!["Sum".into(), String::new(), n0(loads.iter().map(Load::total).sum()), String::new(), n0(a), n0(b)]);
        tables.push((title, table(&format!("Loads the shear check counts under {}", cv.name), &["Load", "w × length", "W, lb", "Acts at, ft", "To A, lb", "To B, lb"], rows)));
    }

    // Every reference value and every factor on it.
    tables.push(("Material, Adjustment factors".into(), factors_table(i, r, cb, cv)));

    // The reactions of every combination.
    let mut head = vec!["Combination".to_string()];
    head.extend(g.names.iter().map(|n| format!("R at {n}, lb")));
    let rows = r.combos.iter().map(|c| std::iter::once(c.name.clone()).chain(c.r_max.iter().map(|x| n0(*x))).collect()).collect();
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    tables.push(("Bearing, Largest reaction".into(), table("Reactions of every combination", &head, rows)));

    if let Some(t) = deflection_table(i, r) {
        tables.push(("Deflection, Deflected shape".into(), t));
    }
    if let Some(w) = &r.wind {
        wind_steps(i, r, w, &mut steps, &mut tables);
    }
    Opened { steps, tables }
}

/// The combinations with wind, and what they pull up at the supports.
fn wind_steps(i: &WoodBeamInput, r: &WoodBeamResult, w: &WindCheck, steps: &mut Vec<WorkStep>, tables: &mut Vec<(String, StepTable)>) {
    let edition = ses_codes::combos::edition_id(&i.asce7).unwrap_or_else(|| i.asce7.clone());
    let refs = || vec![format!("{edition} 2.4.1"), "NDS 2024 Table 2.3.2".into()];
    let title = "Every wind combination";
    let (cb, cv) = (w.bending(), w.shear());
    let s = r.section.s;
    steps.push(WorkStep {
        refs: refs(),
        note: if cb.hogging {
            format!("The beam bends upward, with its bottom edge in compression and unbraced for {} ft.", d3(w.lu_ft))
        } else {
            "The beam bends downward, as under gravity load.".into()
        },
        ..WorkStep::new(
            title,
            "fb = M·12 / S;  fv = 1.5·V / A",
            &format!("fb = {} × 12 / {} = {} psi;  fv = 1.5 × {} / {} = {} psi", d1(cb.m), d3(s), d1(cb.fb_actual), d1(cv.v_design), d3(r.section.area), d1(cv.fv_actual)),
            &format!("bending: {} governs at {} of Fb′ {} psi;  shear: {} governs at {} of Fv′ {} psi", cb.name, pct(cb.bending_ratio), n0(cb.fb_adj), cv.name, pct(cv.shear_ratio), n0(cv.fv_adj)),
        )
    });
    let rows = w
        .combos
        .iter()
        .map(|c| {
            vec![c.name.clone(), factor(c.cd), format!("{}{}", if c.hogging { "−" } else { "" }, n0(c.m)), d3(c.cl), n0(c.fb_actual), n0(c.fb_adj), pct(c.bending_ratio), n0(c.v_design), n0(c.fv_actual), n0(c.fv_adj), pct(c.shear_ratio)]
        })
        .collect();
    tables.push((title.into(), table("Every ASD combination with wind (− bends upward)", &["Combination", "CD", "M, ft·lb", "CL", "fb, psi", "Fb′, psi", "fb/Fb′", "V, lb", "fv, psi", "Fv′, psi", "fv/Fv′"], rows)));

    let title = "Reactions with wind";
    let worst = (0..w.uplift.len()).max_by(|a, b| w.uplift[*a].0.total_cmp(&w.uplift[*b].0)).unwrap_or(0);
    let names = &r.geometry.names;
    let (subst, result) = if w.lifts() {
        let (up, combo) = &w.uplift[worst];
        let k = w.combos.iter().find(|c| c.name == *combo).map_or([0.0; 5], |c| c.k);
        // The combination that lifts has dead and wind load alone or with
        // loads that hold the beam down.
        let parts: Vec<String> = (0..5)
            .filter(|c| k[*c] != 0.0)
            .map(|c| format!("{} × ({})", factor(k[c]), d1(r.reactions[c].all[worst])))
            .collect();
        (format!("R_{} = {} = {} lb", names[worst], parts.join(" + "), d1(-up)), format!("Support {}: {} lb net uplift under {combo}. Tie the beam down.", names[worst], n0(*up)))
    } else {
        ("every reaction of the table is positive".into(), "no support is lifted".into())
    };
    steps.push(WorkStep { refs: refs(), note: "Dead load counts at 0.6 where it holds the beam down.".into(), ..WorkStep::new(title, "R = k_D·D + k_L·L + k_S·S + k_Lr·Lr + k_W·W, up on the beam positive", &subst, &result) });
    let mut head = vec!["Combination".to_string()];
    head.extend(names.iter().map(|n| format!("R at {n}, lb")));
    let rows = w.combos.iter().map(|c| std::iter::once(c.name.clone()).chain(c.r.iter().map(|x| n0(*x))).collect()).collect();
    let head: Vec<&str> = head.iter().map(String::as_str).collect();
    tables.push((title.into(), table("Reactions of every combination with wind (negative: the support is pulled up)", &head, rows)));
}

fn factors_table(i: &WoodBeamInput, r: &WoodBeamResult, cb: &ComboCheck, cv: &ComboCheck) -> StepTable {
    let f = &r.factors;
    let one = |x: f64| if (x - 1.0).abs() < 1e-9 { "1".to_string() } else { factor(x) };
    let no = || "—".to_string();
    let size = if matches!(i.member, MemberKind::Sawn | MemberKind::Timber) { "CF" } else { "CV" };
    let size_v = if size == "CF" { f.cf } else { f.cv };
    let mut rows = vec![
        vec!["Fb, bending".into(), n0(f.fb), one(cb.cd), one(f.cm_fb), one(f.ct), one(size_v), one(f.ci_fb), one(f.cr), one(cb.cl), f.other_fb.map_or(no(), one), n0(cb.fb_adj)],
        vec!["Fv, shear".into(), n0(f.fv), one(cv.cd), one(f.cm_fv), one(f.ct), no(), one(f.ci_fb), no(), no(), f.other_fv.map_or(no(), one), n0(cv.fv_adj)],
        vec!["Fc⊥, bearing".into(), n0(f.fc_perp), no(), one(f.cm_fc_perp), one(f.ct), no(), no(), no(), no(), f.cb.map_or(no(), |c| format!("Cb {}", one(c))), n0(r.bearings.first().map_or(0.0, |b| b.fc_perp_beam))],
        vec!["E, deflection".into(), n0(f.e), no(), one(f.cm_e), one(f.ct_for_e()), no(), one(f.ci_e), no(), no(), no(), n0(f.e * f.cm_e * f.ct_for_e() * f.ci_e)],
        vec!["Emin, stability".into(), n0(f.e_min), no(), one(f.cm_e), one(f.ct_for_e()), no(), one(f.ci_e), no(), no(), no(), n0(f.e_min_adj)],
    ];
    if let (true, Some(h)) = (cb.hogging, &f.hogging) {
        rows[0][0] = "Fb, bending (top edge in tension)".into();
        rows[0][1] = n0(h.fb);
    }
    let lesser = if size == "CV" { "CV (or CL, the lesser)" } else { "CF" };
    table("Every reference value and the factors on it", &["Value, psi", "Reference", "CD", "CM", "Ct", lesser, "Ci", "Cr", "CL", "Other", "Adjusted"], rows)
}

/// The deflection of every span and overhang of a continuous beam against
/// its own limits.
fn deflection_by_span(r: &WoodBeamResult) -> StepTable {
    let rows = r
        .deflection
        .spans
        .iter()
        .map(|s| {
            vec![s.name.clone(), d3(s.limit_ft), format!("{:.3}", s.live_in), format!("{:.3}", s.live_limit_in), format!("{:.3}", s.total_in), format!("{:.3}", s.total_limit_in), s.total_combo.clone()]
        })
        .collect();
    table(
        "Every span and overhang, with the live and snow load placed for it",
        &["Length", "L for the limit, ft", "Δ transient, in", "Limit, in", "Δ total, in", "Limit, in", "Combination"],
        rows,
    )
}

/// The deflected shape of each case at the point the total is largest, on a
/// simple span.
fn deflection_table(i: &WoodBeamInput, r: &WoodBeamResult) -> Option<StepTable> {
    if r.geometry.is_continuous() {
        return Some(deflection_by_span(r));
    }
    let line = &r.geometry.line;
    let (sec, product) = section_of(i).ok()?;
    let (cases, uniform) = case_loads(i, &sec, line).ok()?;
    let ei = r.deflection.ei;
    let kga = shear_modulus(i, product).map(|g| 5.0 / 6.0 * g * sec.area);
    let shape = |c: &SpanLoads| -> Vec<f64> {
        let s = c.solve(line);
        let mut d: Vec<f64> = s.unit_deflection(line).iter().map(|v| v / ei).collect();
        if let Some(kga) = kga {
            for (d, v) in d.iter_mut().zip(s.unit_shear_deflection(line)) {
                *d += v / kga;
            }
        }
        d
    };
    let shapes: Vec<Vec<f64>> = cases.iter().map(shape).collect();
    let find = |name: &str| ses_wood::combos::asd(&i.asce7, false).ok()?.into_iter().find(|c| c.name.replace("D + ", "") == name).map(|c| c.k);
    let live = find(&r.deflection.live_combo).unwrap_or([0.0; 6]);
    let dead = dead_factor(i, r);
    // The transient load of the total is named after its dead load.
    let total_name = r.deflection.spans.first().and_then(|s| s.total_combo.split_once(" + ").map(|x| x.1.to_string())).unwrap_or_default();
    let total = find(&total_name).unwrap_or([0.0; 6]);
    let sum = |k: [f64; 4], q: usize| (0..4).map(|c| k[c] * shapes[c][q]).sum::<f64>();
    let kl = [0.0, live[1], live[2], live[3]];
    let kt = [dead, total[1], total[2], total[3]];
    let grid = shape_grid(line);
    let most = |k: [f64; 4]| (0..grid.len()).max_by(|a, b| sum(k, *a).total_cmp(&sum(k, *b))).unwrap_or(0);
    let (ql, qt) = (most(kl), most(kt));
    let l = line.length() * 12.0;
    let mut rows: Vec<Vec<String>> = (0..4)
        .filter(|c| cases[*c].total().abs() > 1e-9)
        .map(|c| {
            let whole = cases[c].points.is_empty() && cases[c].pieces.len() == 1 && uniform[c] != 0.0;
            // Shear deflection is over and above the bending formula.
            let by_hand = if whole && kga.is_none() { format!("{:.4}", 5.0 * uniform[c] / 12.0 * l.powi(4) / (384.0 * ei)) } else { "not uniform alone".into() };
            let term = |k: f64, q: usize| if k == 0.0 { "—".to_string() } else { format!("{} × {:.4} = {:.4}", factor(k), shapes[c][q], k * shapes[c][q]) };
            vec![CASES[c].to_string(), if whole { format!("{} plf", d1(uniform[c])) } else { format!("{} lb in all", n0(cases[c].total())) }, by_hand, term(kl[c], ql), term(kt[c], qt)]
        })
        .collect();
    rows.push(vec!["Sum".into(), String::new(), String::new(), format!("ΔL = {:.4}", sum(kl, ql)), format!("ΔT = {:.4}", sum(kt, qt))]);
    let heads = [format!("Transient ({}), in", r.deflection.live_combo), format!("Total ({}), in", r.items.iter().find(|x| x.name == "Total deflection").map_or("", |x| x.combo.as_str()))];
    Some(table("Deflection of each case, full load, and its part in each sum", &["Case", "Load", "5wL⁴/384EI, in", &heads[0], &heads[1]], rows))
}

fn dead_factor(i: &WoodBeamInput, r: &WoodBeamResult) -> f64 {
    match i.total_basis {
        TotalBasis::DeadPlusLive => 1.0,
        TotalBasis::HalfDead => 0.5,
        TotalBasis::Creep => r.factors.kcr,
    }
}

/// Each check with its demand, capacity, combination and clause.
pub fn checks(i: &WoodBeamInput, r: &WoodBeamResult) -> Vec<CheckRow> {
    r.items
        .iter()
        .map(|x| {
            let (base, windy) = x.name.strip_suffix(WIND).map_or((x.name.as_str(), false), |b| (b, true));
            let (d, c, code) = match base {
                "Bending" => ("fb", "Fb′", "NDS 2024 3.3".to_string()),
                "Shear" => ("fv", "Fv′", "NDS 2024 3.4.2".into()),
                "Bearing" => ("ℓb needed", "ℓb", "NDS 2024 3.10".into()),
                "Live deflection" => ("ΔL", "limit", format!("L/{}, NDS 2024 3.5", trim(i.live_limit.to_string()))),
                _ => ("ΔT", "limit", format!("L/{}, NDS 2024 3.5", trim(i.total_limit.to_string()))),
            };
            CheckRow {
                label: match x.name.as_str() {
                    "Bearing with wind" => format!("Bearing at {}{WIND}", r.wind.as_ref().map_or("", |w| r.geometry.names[w.bearing.at].as_str())),
                    "Bearing" => format!("Bearing at {}", r.bearing.end),
                    n => n.to_string(),
                },
                demand_sym: d.into(),
                demand: x.demand,
                capacity_sym: c.into(),
                capacity: x.capacity,
                unit: x.unit.clone(),
                ratio: x.ratio,
                at: x.combo.clone(),
                code: if windy && base != "Bearing" { format!("{code}, CD {}", factor(r.wind.as_ref().map_or(1.0, |w| w.combos[0].cd))) } else { code },
            }
        })
        .collect()
}

/// What the beam hands to what holds it: by case, unfactored, and the
/// largest of any ASD combination.
pub fn passes_on(r: &WoodBeamResult) -> StepTable {
    let g = &r.geometry;
    let mut head = vec!["Case".to_string()];
    head.extend(g.names.iter().map(|n| format!("{n}, lb")));
    let least = |hi: f64, lo: f64| if (hi - lo).abs() < 0.5 { n0(hi) } else { format!("{} ({})", n0(hi), n0(lo)) };
    let mut rows: Vec<Vec<String>> = r
        .reactions
        .iter()
        .filter(|x| x.max.iter().chain(&x.min).any(|v| v.abs() > 0.5))
        .map(|x| std::iter::once(short(&x.case).to_string()).chain(x.max.iter().zip(&x.min).map(|(hi, lo)| least(*hi, *lo))).collect())
        .collect();
    if let Some(w) = r.wind.as_ref().filter(|w| w.lifts()) {
        rows.push(std::iter::once("Net uplift, ASD".to_string()).chain(w.uplift.iter().map(|(up, combo)| if *up > 0.5 { format!("{} ({combo})", n0(*up)) } else { "none".into() })).collect());
    }
    rows.push(std::iter::once("Largest ASD".to_string()).chain(r.bearings.iter().map(|b| format!("{} ({})", n0(b.reaction), b.combo))).collect());
    StepTable { steps: Vec::new(), title: "Loads to the supports below, by case (unfactored)".into(), head, rows }
}

/// The codes this run is worked to.
pub fn basis(i: &WoodBeamInput) -> Vec<String> {
    basis_of(&i.asce7)
}

/// The same for any wood member checked by ASD.
pub fn basis_of(asce7: &str) -> Vec<String> {
    let edition = ses_codes::combos::edition_id(asce7).unwrap_or_else(|| asce7.to_string());
    let ibc = match asce7 {
        "asce-7-22" => "IBC 2024",
        "asce-7-16" => "IBC 2021",
        _ => "",
    };
    [ibc.to_string(), format!("{edition} 2.4.1 (ASD combinations)"), "NDS 2024 (ASD)".into()].into_iter().filter(|s| !s.is_empty()).collect()
}

/// The numbers the checks rest on, found again another way.
pub fn second(i: &WoodBeamInput, r: &WoodBeamResult) -> Vec<SecondLook> {
    let mut out = Vec::new();
    let Some((cb, cv)) = governing(r) else { return out };
    let g = &r.geometry;
    let line = &g.line;
    let look = |what: String, by: &str, sheet: f64, again: f64, unit: &str, within: f64| SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within };
    const FEM: &str = "direct stiffness, 160 elements";
    let split = |loads: &[Load]| -> (Vec<Piece>, Vec<Point>) { (loads.iter().filter_map(|l| l.piece).collect(), loads.iter().filter_map(|l| l.point).collect()) };
    let kga = section_of(i).ok().and_then(|(s, p)| shear_modulus(i, p).map(|g| 5.0 / 6.0 * g * s.area));

    let under = loads_under(i, r, &cb.k, &cb.on);
    let total: f64 = under.iter().map(Load::total).sum();
    out.push(look(format!("Sum of the reactions, {}", cb.name), "every factored load added up", cb.r.iter().sum(), total, "lb", 1e-6));
    let (pieces, points) = split(&under);
    if let Some(s) = stiffness::solve(line, &pieces, &points, r.deflection.ei, None) {
        for (k, name) in g.names.iter().enumerate() {
            out.push(look(format!("Reaction at {name}, {}", cb.name), FEM, cb.r[k], s.reactions[k], "lb", 0.002));
        }
        out.push(look(format!("Largest moment, {}", cb.name), FEM, cb.m, if cb.hogging { s.hogging } else { s.sagging }, "ft·lb", 0.005));
    }
    if let (Some(w), Ok((sec, _))) = (&r.wind, section_of(i))
        && let Ok(wind) = wind_loads(i, &sec, line)
        && let Some(s) = stiffness::solve(line, &wind.pieces, &wind.points, r.deflection.ei, None)
    {
        for (k, name) in g.names.iter().enumerate() {
            out.push(look(format!("Reaction at {name}, wind alone"), FEM, w.reactions[k], s.reactions[k], "lb", 0.002));
        }
    }
    if !g.is_continuous() {
        let (a, b) = ends(&shear_loads(i, r, cv), line.length(), line.start);
        out.push(look(format!("Design shear, {}", cv.name), "moments of the counted loads about each end", cv.v_design, a.abs().max(b.abs()), "lb", 1e-4));
        // The worst total deflection over every combination.
        let dead = dead_factor(i, r);
        let worst = ses_wood::combos::asd(&i.asce7, false)
            .unwrap_or_default()
            .iter()
            .filter_map(|c| {
                let k = [dead, c.k[1], c.k[2], c.k[3]];
                let (pieces, points) = split(&loads_under(i, r, &k, &[[1.0; 4]]));
                stiffness::solve(line, &pieces, &points, r.deflection.ei, kga).map(|s| s.down)
            })
            .fold(0.0, f64::max);
        out.push(look("Total deflection, worst combination".into(), FEM, r.deflection.total_in, worst, "in", 0.01));
    } else if kga.is_none() {
        let (pieces, points) = split(&loads_under(i, r, &[1.0, 0.0, 0.0, 0.0], &vec![[1.0; 4]; line.segments().len()]));
        if let Some(s) = stiffness::solve(line, &pieces, &points, r.deflection.ei, None) {
            out.push(look("Dead load deflection".into(), FEM, r.deflection.dead_in, s.down.max(s.up), "in", 0.01));
        }
    }
    out
}
