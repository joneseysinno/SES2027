//! The audit sheet: a calculation laid out for verification by more than
//! one reviewer.
//!
//! It names exactly what is reviewed (method, version, input fingerprint),
//! gives each reviewer a column to tick and a place to sign, and walks
//! through every input and every worked step. Beside each printed equation
//! it shows SES's own re-evaluation of the arithmetic ([`crate::verify`]),
//! so a reviewer sees at once where the printed numbers do not follow.
//! Comments are logged with the preparer's response, cycle by cycle.

use std::fmt::Write;

use serde_json::Value;
use ses_calc::Governing;
use ses_calc::schema::{InputSpec, Kind, Schema};
use ses_calc::sketch::View;
use ses_calc::work::WorkStep;

use crate::doc::{Meta, Report, label_of, num, shown_value, table_input_html, worst_each};
use crate::math::{equations_html, text_html};
use crate::verify::{Recheck, recheck};
use crate::{esc, pct};

/// Reviewer roles when the page does not name its own.
pub const DEFAULT_REVIEWERS: [&str; 3] = ["Checker", "Peer reviewer", "Approver"];

/// Questions every reviewer answers for the whole calculation.
pub const CHECKLIST: [&str; 14] = [
    "The design codes and editions are those adopted for the project.",
    "The structure, member, and scope match the drawings and the request.",
    "Geometry, spans, heights and dimensions match the drawings.",
    "Material grades and properties match the specifications.",
    "Loads are complete: dead, live, snow, wind, seismic, earth, as they apply.",
    "Load combinations are complete and the governing one is found.",
    "Supports, boundary conditions and the load path are modelled correctly.",
    "Values linked from the project criteria are current.",
    "Units are consistent from input to result.",
    "Assumptions are stated and are reasonable for this structure.",
    "Every warning and note on the sheet has been resolved or carried forward.",
    "An independent approximate check agrees with the governing results.",
    "Detailing (cover, spacing, development, connections) is met or carried to the drawings.",
    "What the drawings show agrees with this calculation.",
];

/// Everything an audit sheet reads.
pub struct Audit<'a> {
    pub meta: &'a Meta,
    pub schema: Option<&'a Schema>,
    pub value: &'a Value,
    /// Inputs that read a project value: path and where it comes from.
    pub linked: &'a [(String, String)],
    pub views: &'a [View],
    pub steps: &'a [WorkStep],
    pub governing: &'a [Governing],
    pub passes: Option<bool>,
    pub warnings: &'a [String],
    /// Reviewer roles, one column each. Empty: [`DEFAULT_REVIEWERS`].
    pub reviewers: &'a [String],
}

/// The audit sheet as one printable HTML document.
pub fn audit_html(a: &Audit) -> String {
    let reviewers: Vec<String> = if a.reviewers.is_empty() {
        DEFAULT_REVIEWERS.iter().map(|s| s.to_string()).collect()
    } else {
        a.reviewers.to_vec()
    };
    let n = reviewers.len();
    let rechecks: Vec<Vec<Recheck>> = a.steps.iter().map(|s| recheck(&s.subst, &s.result)).collect();
    let mut r = Report::new("Audit sheet", a.meta);
    let mut h = String::from(r#"<div class="audit">"#);

    // 1. What is reviewed and who signs.
    let _ = write!(
        h,
        r#"<p>This sheet records the independent review of the calculation named above. It is valid only for method <b>{}</b> with input fingerprint <b>{}</b>: a change to any input or a new method version is a new calculation and needs a new review.</p>"#,
        esc(&a.meta.method_id),
        esc(&a.meta.fingerprint),
    );
    h.push_str("<h2>1. Review record</h2>");
    h.push_str(r#"<table class="signoff"><thead><tr><th>Role</th><th>Name</th><th>Firm / licence</th><th>Cycle</th><th>Date</th><th>Method of check</th><th>Disposition</th><th>Signature</th></tr></thead><tbody>"#);
    for role in &reviewers {
        let _ = write!(
            h,
            r#"<tr><td><b>{}</b></td><td></td><td></td><td class="disp"><span class="box"></span>1 <span class="box"></span>2 <span class="box"></span>3</td><td></td><td class="disp"><span class="box"></span>Line by line<br><span class="box"></span>Independent calc<br><span class="box"></span>Spot check</td><td class="disp"><span class="box"></span>Accepted<br><span class="box"></span>Accepted with comments<br><span class="box"></span>Revise and resubmit</td><td></td></tr>"#,
            esc(role)
        );
    }
    h.push_str("</tbody></table>");
    h.push_str(r#"<p class="legend">Mark each box: <b>✓</b> checked and agrees; <b>✗</b> disagrees (write a comment number); <b>N/A</b> does not apply. Each reviewer uses their own column and initials it. A second-cycle review uses a new copy of this sheet.</p>"#);

    // 2. Results under review.
    h.push_str("<h2>2. Results under review</h2>");
    let verdict = match a.passes {
        Some(true) => r#"<div class="banner ok">The calculation reports that every check passes.</div>"#,
        Some(false) => r#"<div class="banner bad">The calculation reports that one or more checks fail.</div>"#,
        None => r#"<div class="banner warn">The calculation reports no overall verdict.</div>"#,
    };
    h.push_str(verdict);
    let checks = worst_each(a.governing);
    if !checks.is_empty() {
        h.push_str("<table><thead><tr><th>Governing check</th><th class=\"r\">Demand / capacity</th><th></th>");
        reviewer_heads(&mut h, &reviewers);
        h.push_str("</tr></thead><tbody>");
        for g in &checks {
            let _ = write!(
                h,
                r#"<tr><td>{}</td><td class="r">{}</td><td class="{}">{}</td>"#,
                esc(&g.label),
                pct(g.ratio),
                if g.ok { "ok" } else { "ng" },
                if g.ok { "OK" } else { "NG" }
            );
            ticks(&mut h, n);
            h.push_str("</tr>");
        }
        h.push_str("</tbody></table>");
    }
    if !a.warnings.is_empty() {
        h.push_str("<h3>Warnings and notes on the sheet</h3><table><thead><tr><th class=\"n\">#</th><th>Note</th>");
        reviewer_heads(&mut h, &reviewers);
        h.push_str("</tr></thead><tbody>");
        for (k, w) in a.warnings.iter().enumerate() {
            let _ = write!(h, r#"<tr><td class="n">W{}</td><td>{}</td>"#, k + 1, text_html(w));
            ticks(&mut h, n);
            h.push_str("</tr>");
        }
        h.push_str("</tbody></table>");
    }

    // 3. Arithmetic re-check summary.
    let all: Vec<(usize, &Recheck)> = rechecks
        .iter()
        .enumerate()
        .flat_map(|(k, v)| v.iter().map(move |x| (k, x)))
        .collect();
    let differ: Vec<&(usize, &Recheck)> = all.iter().filter(|(_, x)| !x.agrees).collect();
    h.push_str("<h2>3. Arithmetic re-check</h2>");
    let _ = write!(
        h,
        r#"<p>SES read the printed substitution of every step on its own, evaluated it with its units, and compared the answer with the printed result. <b>{}</b> equations were re-evaluated in <b>{}</b> steps; <b>{}</b> agree and <b>{}</b> differ by more than the printed rounding plus 0.5%. Lines that hold symbols or words are not re-evaluated; the reviewer checks those by hand. A machine re-check does not replace the reviewer's.</p>"#,
        all.len(),
        a.steps.len(),
        all.len() - differ.len(),
        differ.len()
    );
    if differ.is_empty() {
        if !all.is_empty() {
            h.push_str(r#"<div class="banner ok">Every re-evaluated equation agrees with its printed result.</div>"#);
        }
    } else {
        h.push_str(r#"<div class="banner bad">These printed results do not follow from their printed substitution. Each needs a comment.</div><table><thead><tr><th class="n">Step</th><th>Quantity</th><th>Printed substitution</th><th class="r">Re-evaluated</th><th class="r">Printed</th></tr></thead><tbody>"#);
        for (k, x) in &differ {
            let _ = write!(
                h,
                r#"<tr><td class="n">{}</td><td>{}</td><td>{}</td><td class="r">{}</td><td class="r">{}</td></tr>"#,
                esc(&a.steps[*k].number(*k)),
                text_html(&x.lhs),
                text_html(&x.expr),
                num(x.computed),
                esc(&x.printed)
            );
        }
        h.push_str("</tbody></table>");
    }

    // 4. Inputs.
    if let Some(schema) = a.schema {
        h.push_str(r#"<div class="pb"></div><h2>4. Inputs</h2><p>Each input against its source: the drawings, the geotechnical report, the project criteria. A linked value comes from the project and is checked there.</p>"#);
        let mut no = 0;
        if schema.groups.is_empty() {
            // A hand-built form: every stored value, by its path.
            h.push_str(r#"<table><thead><tr><th class="n">#</th><th>Input</th><th>Value</th>"#);
            reviewer_heads(&mut h, &reviewers);
            h.push_str("</tr></thead><tbody>");
            for (path, shown) in crate::doc::flat_inputs(a.value) {
                no += 1;
                let _ = write!(h, r#"<tr><td class="n">I{no}</td><td>{}</td><td>{}</td>"#, esc(&path), esc(&shown));
                ticks(&mut h, n);
                h.push_str("</tr>");
            }
            h.push_str("</tbody></table>");
        }
        for g in schema.groups.iter().filter(|g| g.applies(a.value)) {
            let rows: Vec<&InputSpec> = schema.in_group(&g.id).filter(|i| i.applies(a.value)).collect();
            if rows.is_empty() {
                continue;
            }
            let _ = write!(h, "<h3>{}</h3>", esc(&g.label));
            if let Some(v) = g.view.as_ref().and_then(|id| a.views.iter().find(|v| &v.id == id)) {
                h.push_str(&crate::svg::view_html(v));
            }
            h.push_str(r#"<table><thead><tr><th class="n">#</th><th>Input</th><th>Value</th><th>Source</th><th>Governed by</th>"#);
            reviewer_heads(&mut h, &reviewers);
            h.push_str("</tr></thead><tbody>");
            for spec in &rows {
                no += 1;
                let v = a.value.pointer(&spec.path);
                let source = source_of(spec, v, a.linked);
                let code = spec.code.iter().map(|c| c.short()).collect::<Vec<_>>().join("; ");
                let _ = write!(
                    h,
                    r#"<tr><td class="n">I{no}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td>"#,
                    esc(&label_of(spec)),
                    esc(&shown_value(spec, v)),
                    esc(&source),
                    esc(&code)
                );
                ticks(&mut h, n);
                h.push_str("</tr>");
                if matches!(spec.kind, Kind::Table { .. }) {
                    let _ = write!(h, r#"<tr><td></td><td colspan="{}">{}</td></tr>"#, 4 + n, table_input_html(spec, v));
                }
            }
            h.push_str("</tbody></table>");
        }
    }

    // 5. Steps.
    if !a.steps.is_empty() {
        h.push_str(r#"<div class="pb"></div><h2>5. Step-by-step verification</h2><p>For each step every reviewer confirms four things: the equation and clause apply to this case; the substituted values are the inputs or earlier results; the arithmetic and units are right; and the conclusion follows. The SES line under the equations is the machine re-check of the printed arithmetic.</p>"#);
        let mut group = String::new();
        for (k, s) in a.steps.iter().enumerate() {
            if !s.group.is_empty() && s.group != group {
                group = s.group.clone();
                let _ = write!(h, "<h3>{}</h3>", esc(&group));
            }
            h.push_str(&audit_step(k, s, &rechecks[k], &reviewers));
        }
    }

    // 6. Checklist.
    h.push_str(r#"<div class="pb"></div><h2>6. General review checklist</h2><table><thead><tr><th class="n">#</th><th>The reviewer confirms that</th>"#);
    reviewer_heads(&mut h, &reviewers);
    h.push_str("</tr></thead><tbody>");
    for (k, q) in CHECKLIST.iter().enumerate() {
        let _ = write!(h, r#"<tr><td class="n">G{}</td><td>{}</td>"#, k + 1, esc(q));
        ticks(&mut h, n);
        h.push_str("</tr>");
    }
    h.push_str("</tbody></table>");

    // 7. Comments.
    h.push_str(r#"<h2>7. Comments and resolution</h2><table><thead><tr><th class="n">No.</th><th>Step / input</th><th>Reviewer</th><th style="width:34%">Comment</th><th style="width:28%">Response (preparer)</th><th>Resolved (initials, date)</th></tr></thead><tbody>"#);
    for k in 1..=14 {
        let _ = write!(h, r#"<tr><td class="n">C{k}</td><td class="line"></td><td></td><td></td><td></td><td></td></tr>"#);
    }
    h.push_str("</tbody></table>");

    // 8. Release.
    h.push_str(r#"<h2>8. Release</h2><p>All comments are resolved and every reviewer above has signed with a disposition of Accepted or Accepted with comments.</p><table class="signoff"><tbody><tr><td style="width:50%"><b>Engineer of record</b><br><br>Name ______________________ Date __________</td><td><b>Seal</b><div class="stamp"></div></td></tr></tbody></table>"#);
    h.push_str("</div>");
    r.raw(&h);
    r.finish()
}

fn reviewer_heads(h: &mut String, reviewers: &[String]) {
    for (k, role) in reviewers.iter().enumerate() {
        let _ = write!(h, r#"<th class="tick" title="{}">R{}</th>"#, esc(role), k + 1);
    }
}

fn ticks(h: &mut String, n: usize) {
    for _ in 0..n {
        h.push_str(r#"<td class="tick"></td>"#);
    }
}

fn source_of(spec: &InputSpec, v: Option<&Value>, linked: &[(String, String)]) -> String {
    if let Some((_, why)) = linked.iter().find(|(p, _)| *p == spec.path) {
        return format!("Linked: {why}");
    }
    match (&spec.kind, v) {
        (Kind::Number { optional: true, .. }, None | Some(Value::Null)) => "Method default".into(),
        _ => "Typed".into(),
    }
}

fn audit_step(k: usize, s: &WorkStep, rc: &[Recheck], reviewers: &[String]) -> String {
    let mut h = String::new();
    let state = if rc.is_empty() {
        r#"<span class="verify open">not re-evaluated</span>"#.to_string()
    } else if rc.iter().all(|x| x.agrees) {
        format!(r#"<span class="verify agree">SES re-check: {} of {} agree</span>"#, rc.len(), rc.len())
    } else {
        format!(
            r#"<span class="verify differ">SES re-check: {} of {} differ</span>"#,
            rc.iter().filter(|x| !x.agrees).count(),
            rc.len()
        )
    };
    let _ = write!(
        h,
        r#"<div class="astep"><div class="hd"><span>Step {} — {}</span>{state}</div><div class="bd">"#,
        esc(&s.number(k)),
        esc(&s.title)
    );
    if !s.refs.is_empty() {
        h.push_str(r#"<div class="refs">"#);
        for r in &s.refs {
            let _ = write!(h, "<span>{}</span>", esc(r));
        }
        h.push_str("</div>");
    }
    h.push_str(&equations_html(&s.formula, &s.subst, &s.result));
    for x in rc {
        let _ = write!(
            h,
            r#"<div class="verify {}">SES: {}{} → {} (printed {}){}{}</div>"#,
            if x.agrees { "agree" } else { "differ" },
            if x.lhs.is_empty() { String::new() } else { format!("{} = ", text_html(&x.lhs)) },
            text_html(&x.expr),
            num(x.computed),
            esc(&x.printed),
            x.note.as_ref().map(|n| format!(", unit change left unwritten: {}", esc(n))).unwrap_or_default(),
            if x.agrees { " ✓" } else { " ✗ does not follow" }
        );
    }
    if let Some(c) = &s.check {
        let ratio = c.ratio.filter(|r| r.is_finite()).map(|r| format!(" ({})", pct(r))).unwrap_or_default();
        let _ = write!(
            h,
            r#"<div class="check {}">{}{ratio} — {}</div>"#,
            if c.ok { "ok" } else { "bad" },
            text_html(&c.text),
            if c.ok { "OK" } else { "NG" }
        );
    }
    if !s.note.trim().is_empty() {
        let _ = write!(h, r#"<div class="note">{}</div>"#, text_html(&s.note));
    }
    h.push_str(r#"<table><thead><tr><th>Verified</th>"#);
    reviewer_heads(&mut h, reviewers);
    h.push_str("<th>Comment No.</th></tr></thead><tbody>");
    for q in [
        "Equation and clause apply to this case",
        "Substituted values are the inputs or earlier results",
        "Arithmetic and units",
        "Conclusion follows",
    ] {
        let _ = write!(h, "<tr><td>{q}</td>");
        ticks(&mut h, reviewers.len());
        h.push_str("<td></td></tr>");
    }
    h.push_str("</tbody></table></div></div>");
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_sheet_lists_reviewers_steps_and_rechecks() {
        let steps = vec![
            WorkStep::new("Soil pressure", "pₛ = K γ Hₛ", "pₛ = 0.364 × 110 × 9.50", "pₛ = 380 psf"),
            WorkStep::new("Wrong on purpose", "x = a b", "x = 2 × 3", "x = 7"),
        ];
        let meta = Meta { title: "Wall W1".into(), method_id: "retaining_wall 3.0.0".into(), fingerprint: "abc123".into(), ..Default::default() };
        let reviewers = vec!["Checker".to_string(), "Peer".to_string()];
        let html = audit_html(&Audit {
            meta: &meta,
            schema: None,
            value: &Value::Null,
            linked: &[],
            views: &[],
            steps: &steps,
            governing: &[Governing::ratio("Bending", 0.8)],
            passes: Some(true),
            warnings: &["Check drainage".into()],
            reviewers: &reviewers,
        });
        assert!(html.contains("Audit sheet") && html.contains("abc123"));
        assert!(html.contains("<b>Checker</b>") && html.contains("<b>Peer</b>"));
        assert!(html.contains("1 of 1 agree"));
        assert!(html.contains("does not follow"));
        assert!(html.contains("<b>1</b> differ"), "{html}");
        assert_eq!(html.matches("<table").count(), html.matches("</table>").count());
        assert_eq!(html.matches("<div").count(), html.matches("</div>").count());
    }
}
