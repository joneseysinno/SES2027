//! The calculation package as one printable HTML document: cover block,
//! check summary, every step with typeset equations, and the drawings.
//! Self-contained (inline CSS and SVG) so it prints the same from the app,
//! from a browser, or after it is emailed.

use std::fmt::Write;

use crate::retaining_wall::calc::Results;
use crate::retaining_wall::detail::{detail_svg, loads_svg};
use crate::retaining_wall::inputs::Inputs;
use crate::retaining_wall::math::{MATH_CSS, step_html, text_html};
use crate::retaining_wall::refs::Source;

const REPORT_CSS: &str = r#"
@page{size:letter;margin:.55in .6in}
*{box-sizing:border-box}
body{margin:0;background:#fff;color:#111;font:13px/1.45 "Segoe UI",Arial,Helvetica,sans-serif}
.page{max-width:7.4in;margin:0 auto;padding:16px}
h1{font-size:20px;margin:0 0 2px}
h2{font-size:15px;margin:22px 0 8px;padding-bottom:3px;border-bottom:2px solid #111;break-after:avoid}
.sub{color:#444;margin:0 0 10px}
.meta{display:grid;grid-template-columns:repeat(4,1fr);border:1px solid #111;margin:10px 0}
.meta div{padding:5px 8px;border-right:1px solid #111}
.meta div:last-child{border-right:0}
.meta b{display:block;font-size:10px;text-transform:uppercase;letter-spacing:.04em;color:#444}
.banner{padding:8px 10px;border:1.5px solid;margin:8px 0;font-weight:600}
.banner.ok{border-color:#1d6b35;color:#1d6b35}
.banner.bad{border-color:#a11818;color:#a11818}
.summary{margin:6px 0 10px}
.warn{margin:4px 0;padding-left:16px}
table{border-collapse:collapse;width:100%;font-size:12px}
th,td{border:1px solid #999;padding:3px 6px;text-align:left;vertical-align:top}
th{background:#eee}
td.n{white-space:nowrap;width:3.2em}
td.ok{color:#1d6b35;font-weight:700;white-space:nowrap}
td.ng{color:#a11818;font-weight:700;white-space:nowrap}
td.r{text-align:right;white-space:nowrap}
.step{border:1px solid #bbb;border-radius:3px;margin:8px 0;padding:8px 10px;break-inside:avoid}
.step h3{font-size:13.5px;margin:0 0 3px}
.step h3 .num{color:#444;margin-right:6px}
.refs{font-size:11px;color:#333;margin:0 0 6px}
.refs span{display:inline-block;margin-right:10px}
.refs .src{font-weight:700}
.check{margin-top:6px;font-weight:600}
.check.ok{color:#1d6b35}
.check.bad{color:#a11818}
.note{font-size:11.5px;color:#333;margin-top:5px}
.fig{break-before:page;break-inside:avoid;margin-top:10px}
.fig svg{width:100%;height:auto;border:1px solid #999}
.sources{font-size:11.5px}
@media screen{body{background:#e9e9e9}.page{background:#fff;margin:16px auto;box-shadow:0 1px 4px rgba(0,0,0,.2);padding:.55in .6in}}
"#;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The full report. `summary` is the designer's one-paragraph description.
pub fn report_html(inp: &Inputs, r: &Results, summary: &str) -> String {
    let mut h = String::with_capacity(256 * 1024);
    let project = if inp.meta.project.trim().is_empty() {
        "Untitled project"
    } else {
        inp.meta.project.trim()
    };
    let _ = write!(
        h,
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{} — retaining wall calculations</title><style>{REPORT_CSS}{MATH_CSS}</style></head><body><div class="page">"#,
        esc(project)
    );
    let _ = write!(
        h,
        r#"<h1>{}</h1><p class="sub">{} — calculations per ACI 318-19 and Bowles, Foundation Analysis and Design, 5th ed. Per 1 ft of wall.</p>"#,
        esc(project),
        esc(inp.kind.name())
    );
    let cell = |k: &str, v: &str| {
        format!(
            "<div><b>{k}</b>{}</div>",
            esc(if v.trim().is_empty() { "—" } else { v })
        )
    };
    let _ = write!(
        h,
        r#"<div class="meta">{}{}{}{}</div>"#,
        cell("Engineer", &inp.meta.engineer),
        cell("Date", &inp.meta.date),
        cell("Sheet", &inp.meta.sheet),
        cell("Wall", inp.kind.name())
    );
    let failing: Vec<_> = r
        .steps
        .iter()
        .filter(|s| s.check.as_ref().is_some_and(|c| !c.ok))
        .collect();
    if r.steps.is_empty() {
        h.push_str(r#"<div class="banner bad">No calculations: the inputs are not valid.</div>"#);
    } else if r.all_ok {
        h.push_str(r#"<div class="banner ok">All checks are satisfied.</div>"#);
    } else {
        let _ = write!(
            h,
            r#"<div class="banner bad">{} check(s) are not satisfied.</div>"#,
            failing.len().max(1)
        );
    }
    if !summary.trim().is_empty() {
        let _ = write!(h, r#"<p class="summary">{}</p>"#, text_html(summary));
    }
    if !r.warnings.is_empty() {
        h.push_str("<ul class=\"warn\">");
        for w in &r.warnings {
            let _ = write!(h, "<li>{}</li>", text_html(w));
        }
        h.push_str("</ul>");
    }

    // check summary
    if r.steps.iter().any(|s| s.check.is_some()) {
        h.push_str("<h2>Summary of checks</h2><table><thead><tr><th>Step</th><th>Check</th><th>Result</th><th>Ratio</th><th></th></tr></thead><tbody>");
        for s in r.steps.iter().filter(|s| s.check.is_some()) {
            let c = s.check.as_ref().unwrap();
            let ratio = c
                .ratio
                .filter(|x| x.is_finite())
                .map(|x| format!("{x:.2}"))
                .unwrap_or_default();
            let _ = write!(
                h,
                r#"<tr><td class="n">{}</td><td>{}</td><td>{}</td><td class="r">{}</td><td class="{}">{}</td></tr>"#,
                esc(&s.n),
                esc(&s.title),
                text_html(&c.text),
                ratio,
                if c.ok { "ok" } else { "ng" },
                if c.ok { "OK" } else { "NG" }
            );
        }
        h.push_str("</tbody></table>");
    }

    // the steps, by group
    for g in r.groups() {
        let steps: Vec<_> = r.steps.iter().filter(|s| s.group == *g).collect();
        if steps.is_empty() {
            continue;
        }
        let _ = write!(h, "<h2>{}</h2>", esc(&g.title_for(r.kind)));
        for s in steps {
            let _ = write!(
                h,
                r#"<div class="step"><h3><span class="num">{}</span>{}</h3>"#,
                esc(&s.n),
                esc(&s.title)
            );
            if !s.refs.is_empty() {
                h.push_str(r#"<div class="refs">"#);
                for c in &s.refs {
                    let _ = write!(
                        h,
                        r#"<span><span class="src">{} {}</span> {}{}</span>"#,
                        esc(c.source.short()),
                        esc(&c.loc),
                        text_html(&c.title),
                        if c.confirm {
                            " (number to confirm)"
                        } else {
                            ""
                        }
                    );
                }
                h.push_str("</div>");
            }
            h.push_str(&step_html(s));
            if let Some(c) = &s.check {
                let _ = write!(
                    h,
                    r#"<div class="check {}">{} {}</div>"#,
                    if c.ok { "ok" } else { "bad" },
                    if c.ok { "OK:" } else { "NOT SATISFIED:" },
                    text_html(&c.text)
                );
            }
            if !s.note.trim().is_empty() {
                let _ = write!(h, r#"<div class="note">{}</div>"#, text_html(&s.note));
            }
            h.push_str("</div>");
        }
    }

    // drawings
    if !r.steps.is_empty() {
        let _ = write!(
            h,
            r#"<div class="fig"><h2>Section detail and design diagrams</h2>{}</div><div class="fig"><h2>Loads on the wall</h2>{}</div>"#,
            detail_svg(inp, r),
            loads_svg(inp, r)
        );
    }

    // sources
    let mut used: Vec<Source> = r
        .steps
        .iter()
        .flat_map(|s| s.refs.iter().map(|c| c.source))
        .collect();
    used.sort();
    used.dedup();
    if !used.is_empty() {
        h.push_str(r#"<h2>References</h2><ul class="sources">"#);
        for s in used {
            let _ = write!(h, "<li>{}</li>", esc(s.long()));
        }
        h.push_str("</ul>");
    }
    h.push_str("</div></body></html>");
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retaining_wall::{analyze, design_summary, solve};

    #[test]
    fn report_has_every_step_and_both_drawings() {
        let mut i = Inputs::cantilever_example();
        i.meta.engineer = "A & B <test>".into();
        i.cant.slab = true;
        i.cant.wind_top = 300.0;
        let d = solve(&i).inputs;
        let r = analyze(&d);
        let h = report_html(&d, &r, &design_summary(&d));
        assert!(h.starts_with("<!doctype html>") && h.ends_with("</html>"));
        for s in &r.steps {
            assert!(h.contains(&esc(&s.title)), "{}", s.title);
        }
        assert_eq!(h.matches("<svg").count(), 2);
        assert!(h.contains("A &amp; B &lt;test&gt;"));
        assert!(
            !h.contains("q_max") && !h.contains("M_u"),
            "symbols are typeset"
        );
        assert!(h.contains("ASCE/SEI 7") && h.contains("International Building Code"));
    }
}
