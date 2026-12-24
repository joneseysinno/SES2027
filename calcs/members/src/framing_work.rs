//! Worked steps and free bodies of the design aids that size one demand in
//! several materials (ADR 0078, 0087): every number printed is one the check
//! computed.

use ses_calc::fbd::{Diagram, FreeBody, num, simple_span, standing};
use ses_calc::work::{Work, WorkStep};

fn step(title: &str, formula: &str, subst: String, result: String, refs: &[&str]) -> WorkStep {
    WorkStep {
        title: title.into(),
        formula: formula.into(),
        subst,
        result,
        refs: refs.iter().map(|r| r.to_string()).collect(),
        ..Default::default()
    }
}

/// The design aids that size one demand in several materials (beam,
/// column): every option's steps, grouped by option, beside a free body of
/// the demand with its loads case by case.
pub mod options {
    use super::*;
    use ses_check::{BeamDemand, CaseLoads, ColumnDemand, MemberOption};

    fn cases(loads: &CaseLoads) -> Vec<(String, f64)> {
        loads.loads.iter().filter(|l| l.axial != 0.0).map(|l| (format!("{} ({})", l.case.symbol(), "service"), l.axial)).collect()
    }

    /// The span with each case's line load stacked, held by statics.
    pub fn beam_body(d: &BeamDemand, which: &[Diagram]) -> FreeBody {
        let l = d.span_ft.max(0.5);
        let lines: Vec<_> = cases(&d.loads_plf).into_iter().map(|(what, w)| (0.0, l, w, w, what)).collect();
        let id = if which.is_empty() { "fbd-loads" } else { "fbd-loads-vm" };
        let mut b = simple_span(id, "Free body, service loads by case (each option factors them its own way)", l, 0.0, &[], &lines, false);
        b.note("Each option applies its own combinations (strength for concrete and steel, ASD for wood) to these service loads.");
        b.with_diagrams("m", which)
    }

    /// The column with each case's axial load on its cap.
    pub fn column_body(d: &ColumnDemand) -> FreeBody {
        let h = d.length_ft.max(0.5);
        let down: Vec<_> = cases(&d.loads).into_iter().map(|(what, p)| (p, what)).collect();
        standing("fbd-loads", "Free body, service loads by case", h, 0.0, &down, 0.0, &[], true).with_diagrams("m", &[Diagram::Axial])
    }

    fn add_options(w: &mut Work, options: &[&MemberOption], body: &dyn Fn(&str) -> FreeBody) {
        for (k, o) in options.iter().enumerate() {
            let group = format!("{} — {}", o.material.label(), o.section);
            for (j, s) in o.steps.iter().enumerate() {
                let mut ws = WorkStep::from(s);
                ws.n = format!("{}.{}", k + 2, j + 1);
                ws.group = group.clone();
                let n = ws.n.clone();
                w.steps.push(ws);
                w.add_body(&n, body(&s.title));
            }
        }
    }

    pub fn beam_work(d: &BeamDemand, options: &[&MemberOption]) -> Work {
        let mut w = Work::default();
        let total: f64 = d.loads_plf.loads.iter().map(|l| l.axial).sum();
        let l = d.span_ft;
        w.steps.push(WorkStep {
            n: "1".into(),
            ..step(
                "Service loads and reactions",
                "R = w L / 2;  M = w L² / 8 (each case)",
                format!("Σw = {} plf;  L = {} ft", num(total), num(l)),
                format!("R = {} lb, M = {} ft·lb (sum of service cases)", num(total * l / 2.0), num(total * l * l / 8.0)),
                &[],
            )
        });
        w.add_body("1", beam_body(d, &[Diagram::Shear, Diagram::Moment]));
        add_options(&mut w, options, &|title: &str| {
            if title.contains("hear") || title.contains("Fv") {
                beam_body(d, &[Diagram::Shear])
            } else {
                beam_body(d, &[Diagram::Moment])
            }
        });
        w
    }

    pub fn column_work(d: &ColumnDemand, options: &[&MemberOption]) -> Work {
        let mut w = Work::default();
        let total: f64 = d.loads.loads.iter().map(|l| l.axial).sum();
        w.steps.push(WorkStep {
            n: "1".into(),
            ..step("Service loads on the cap", "P = Σ case loads", format!("{} cases, ℓ = {} ft", d.loads.loads.len(), num(d.length_ft)), format!("ΣP = {} lb (service)", num(total)), &[])
        });
        w.add_body("1", column_body(d));
        add_options(&mut w, options, &|_| column_body(d));
        w
    }
}
