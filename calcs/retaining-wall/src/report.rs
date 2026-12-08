//! The calculation package as one printable HTML document: cover block,
//! check summary, every step with typeset equations, and the drawings.
//! Self-contained (inline CSS and SVG) so it prints the same from the app,
//! from a browser, or after it is emailed.

use std::fmt::Write;

use crate::calc::Results;
use crate::detail::{detail_svg, loads_svg};
use crate::fbd::{fbd_svg, fbd_table_html};
use crate::inputs::Inputs;
use crate::math::{MATH_CSS, step_html, text_html};
use crate::refs::Source;
use crate::schedule::schedule_html;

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
.lead{break-inside:avoid;margin-top:10px}
.lead+.lead{break-before:page}
.lead svg{width:100%;height:auto;border:1px solid #999}
.after-lead{break-before:page}
.fig svg{width:100%;height:auto;border:1px solid #999}
.sources{font-size:11.5px}
.fbd svg{width:100%;height:auto;border:1px solid #999}
.fbd-table,.fbd-sums,.rebar-schedule{font-size:10.5px;margin-top:4px}
.fbd-table td,.fbd-table th,.rebar-schedule td,.rebar-schedule th{padding:2px 4px}
.fbd-sums{width:auto}
.fbd-sums th{text-align:left;font-weight:600}
.rebar-schedule tr.fixed td{background:#fff6d6}
.rebar-schedule tfoot th{background:#f4f4f4}
h2.tight{margin-top:12px}
@media screen{body{background:#e9e9e9}.page{background:#fff;margin:16px auto;box-shadow:0 1px 4px rgba(0,0,0,.2);padding:.55in .6in}}
"#;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The loads on the wall and the section detail, each on its own page, ahead
/// of a summary. Nothing when there is no analysis to draw.
fn lead_drawings(h: &mut String, inp: &Inputs, r: &Results) {
    if r.steps.is_empty() {
        return;
    }
    let _ = write!(
        h,
        r#"<div class="lead"><h2>Loads on the wall</h2>{}</div><div class="lead"><h2>Section detail and design diagrams</h2>{}</div><div class="after-lead"></div>"#,
        loads_svg(inp, r),
        detail_svg(inp, r)
    );
}

/// The section detail alone, with the title block, for printing on its own.
pub fn section_detail_html(inp: &Inputs, r: &Results) -> String {
    // The drawing carries its own title block, so the page is the drawing
    // alone and fits on one sheet.
    let mut h = String::with_capacity(64 * 1024);
    open_doc(&mut h, inp, "section detail");
    if r.steps.is_empty() {
        meta_block(&mut h, inp);
        banner(&mut h, r);
    } else {
        let _ = write!(h, r#"<div class="lead">{}</div>"#, detail_svg(inp, r));
    }
    close_doc(&mut h);
    h
}

/// Calc-package summary: the loads on the wall and the section detail first,
/// then the title block, pass/fail, governing ratios, design summary, free
/// body diagram and reinforcement schedule.
pub fn one_page_html(inp: &Inputs, r: &Results, summary: &str, ratios: &[(String, f64, bool)]) -> String {
    let mut h = String::with_capacity(16 * 1024);
    open_doc(&mut h, inp, "one-page summary");
    meta_block(&mut h, inp);
    lead_drawings(&mut h, inp, r);
    banner(&mut h, r);
    if !summary.trim().is_empty() {
        let _ = write!(h, r#"<p class="summary">{}</p>"#, text_html(summary));
    }
    if !ratios.is_empty() {
        h.push_str("<h2>Governing ratios</h2><table><thead><tr><th>Check</th><th>Utilization</th><th></th></tr></thead><tbody>");
        for (label, ratio, ok) in ratios {
            let pct = if ratio.is_finite() {
                format!("{:.0}%", ratio * 100.0)
            } else {
                "—".into()
            };
            let _ = write!(
                h,
                r#"<tr><td>{}</td><td class="r">{}</td><td class="{}">{}</td></tr>"#,
                esc(label),
                pct,
                if *ok { "ok" } else { "ng" },
                if *ok { "OK" } else { "NG" }
            );
        }
        h.push_str("</tbody></table>");
    }
    if !r.warnings.is_empty() {
        h.push_str("<ul class=\"warn\">");
        for w in &r.warnings {
            let _ = write!(h, "<li>{}</li>", text_html(w));
        }
        h.push_str("</ul>");
    }
    if !r.steps.is_empty() {
        free_body_and_schedule(&mut h, inp, r);
    }
    close_doc(&mut h);
    h
}

/// Free body diagram with its force table, then the reinforcement schedule.
fn free_body_and_schedule(h: &mut String, inp: &Inputs, r: &Results) {
    let _ = write!(
        h,
        r#"<h2 class="tight">Free body diagram</h2><div class="fbd">{}</div>{}<h2 class="tight">Reinforcement schedule</h2>{}"#,
        fbd_svg(inp, r),
        fbd_table_html(inp, r),
        schedule_html(inp)
    );
}

/// Detail summary: check table and each step's formula, result, and pass/fail.
pub fn detail_summary_html(inp: &Inputs, r: &Results, summary: &str) -> String {
    let mut h = String::with_capacity(128 * 1024);
    open_doc(&mut h, inp, "detail summary");
    meta_block(&mut h, inp);
    lead_drawings(&mut h, inp, r);
    banner(&mut h, r);
    if !summary.trim().is_empty() {
        let _ = write!(h, r#"<p class="summary">{}</p>"#, text_html(summary));
    }
    check_table(&mut h, r);
    steps_html(&mut h, r, false);
    close_doc(&mut h);
    h
}

/// Full review set: equations, code vs literature references, notes, and drawings.
pub fn detail_results_html(inp: &Inputs, r: &Results, summary: &str) -> String {
    let mut h = String::with_capacity(256 * 1024);
    open_doc(&mut h, inp, "detail results");
    meta_block(&mut h, inp);
    banner(&mut h, r);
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
    check_table(&mut h, r);
    if !r.steps.is_empty() {
        free_body_and_schedule(&mut h, inp, r);
    }
    steps_html(&mut h, r, true);
    if !r.steps.is_empty() {
        let _ = write!(
            h,
            r#"<div class="fig"><h2>Section detail and design diagrams</h2>{}</div><div class="fig"><h2>Loads on the wall</h2>{}</div>"#,
            detail_svg(inp, r),
            loads_svg(inp, r)
        );
    }
    sources_html(&mut h, r);
    close_doc(&mut h);
    h
}

/// The full report (detail results). Kept for callers that still want one document.
pub fn report_html(inp: &Inputs, r: &Results, summary: &str) -> String {
    detail_results_html(inp, r, summary)
}

/// Printed header and footer: "SES" and the document name at the top, page
/// numbers at the bottom. With page margin boxes Chromium (WebView2) prints
/// these in place of its own title-and-URL header and footer.
fn page_boxes(title: &str) -> String {
    let css_str = |s: &str| {
        let mut o = String::from("\"");
        for c in s.chars() {
            match c {
                '"' | '\\' => {
                    o.push('\\');
                    o.push(c);
                }
                '\n' | '\r' | '<' | '>' => o.push(' '),
                _ => o.push(c),
            }
        }
        o.push('"');
        o
    };
    format!(
        "@page{{@top-left{{content:\"SES\";font:600 9px Arial,sans-serif;color:#333}}@top-right{{content:{};font:9px Arial,sans-serif;color:#333}}@bottom-left{{content:\"SES\";font:9px Arial,sans-serif;color:#555}}@bottom-right{{content:\"Page \" counter(page) \" of \" counter(pages);font:9px Arial,sans-serif;color:#555}}}}",
        css_str(title)
    )
}

fn open_doc(h: &mut String, inp: &Inputs, kind: &str) {
    let project = if inp.meta.project.trim().is_empty() {
        "Untitled project"
    } else {
        inp.meta.project.trim()
    };
    let _ = write!(
        h,
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>SES — {} — retaining wall {kind}</title><style>{REPORT_CSS}{MATH_CSS}{}</style></head><body><div class="page">"#,
        esc(project),
        page_boxes(&format!("{project} — retaining wall {kind}"))
    );
    if kind == "section detail" {
        return;
    }
    let _ = write!(
        h,
        r#"<h1>{}</h1><p class="sub">{} — {kind} per ACI 318-19 and Bowles, Foundation Analysis and Design, 5th ed. Per 1 ft of wall.</p>"#,
        esc(project),
        esc(inp.kind.name())
    );
}

fn meta_block(h: &mut String, inp: &Inputs) {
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
}

fn banner(h: &mut String, r: &Results) {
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
}

fn check_table(h: &mut String, r: &Results) {
    if !r.steps.iter().any(|s| s.check.is_some()) {
        return;
    }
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

fn steps_html(h: &mut String, r: &Results, split_refs: bool) {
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
                if split_refs {
                    let code: Vec<_> = s.refs.iter().filter(|c| !c.source.literature()).collect();
                    let lit: Vec<_> = s.refs.iter().filter(|c| c.source.literature()).collect();
                    if !code.is_empty() {
                        h.push_str(r#"<div class="refs"><b>Code: </b>"#);
                        write_refs(h, &code);
                        h.push_str("</div>");
                    }
                    if !lit.is_empty() {
                        h.push_str(r#"<div class="refs"><b>Literature: </b>"#);
                        write_refs(h, &lit);
                        h.push_str("</div>");
                    }
                } else {
                    h.push_str(r#"<div class="refs">"#);
                    write_refs(h, &s.refs.iter().collect::<Vec<_>>());
                    h.push_str("</div>");
                }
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
}

fn write_refs(h: &mut String, refs: &[&crate::refs::CodeRef]) {
    for c in refs {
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
}

fn sources_html(h: &mut String, r: &Results) {
    let mut used: Vec<Source> = r
        .steps
        .iter()
        .flat_map(|s| s.refs.iter().map(|c| c.source))
        .collect();
    used.sort();
    used.dedup();
    if used.is_empty() {
        return;
    }
    let code: Vec<_> = used.iter().copied().filter(|s| !s.literature()).collect();
    let lit: Vec<_> = used.iter().copied().filter(|s| s.literature()).collect();
    if !code.is_empty() {
        h.push_str(r#"<h2>Code references</h2><ul class="sources">"#);
        for s in code {
            let _ = write!(h, "<li>{}</li>", esc(s.long()));
        }
        h.push_str("</ul>");
    }
    if !lit.is_empty() {
        h.push_str(r#"<h2>Literature references</h2><ul class="sources">"#);
        for s in lit {
            let _ = write!(h, "<li>{}</li>", esc(s.long()));
        }
        h.push_str("</ul>");
    }
}

fn close_doc(h: &mut String) {
    h.push_str("</div></body></html>");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analyze, design_summary, solve};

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
        // Section detail, loads, and the free body.
        assert_eq!(h.matches("<svg").count(), 3);
        assert!(h.contains("A &amp; B &lt;test&gt;"));
        assert!(
            !h.contains("q_max") && !h.contains("M_u"),
            "symbols are typeset"
        );
        assert!(h.contains("ASCE/SEI 7") && h.contains("International Building Code"));
    }

    #[test]
    fn one_page_shows_the_free_body_and_the_schedule() {
        for i in [Inputs::default(), Inputs::cantilever_example()] {
            let d = solve(&i).inputs;
            let r = analyze(&d);
            let h = one_page_html(&d, &r, &design_summary(&d), &[]);
            assert!(h.contains("Free body diagram") && h.contains("fbd-svg"));
            assert!(h.contains("Reinforcement schedule") && h.contains("Total reinforcing steel"));
        }
    }
}

#[cfg(test)]
mod lead_tests {
    use super::*;
    use crate::{analyze, solve};

    #[test]
    fn summaries_lead_with_the_loads_and_the_section_detail() {
        let d = solve(&Inputs::cantilever_example()).inputs;
        let r = analyze(&d);
        let one = one_page_html(&d, &r, "summary", &[("Stem".into(), 0.5, true)]);
        let loads = one.find("<h2>Loads on the wall</h2>").unwrap();
        let section = one.find("<h2>Section detail and design diagrams</h2>").unwrap();
        let ratios = one.find("<h2>Governing ratios</h2>").unwrap();
        assert!(loads < section && section < ratios);
        let ds = detail_summary_html(&d, &r, "summary");
        assert!(ds.find("Loads on the wall").unwrap() < ds.find("<h2>Summary of checks</h2>").unwrap());
        // Printed header and footer say SES, with page numbers.
        for html in [&one, &ds, &section_detail_html(&d, &r)] {
            assert!(html.contains("<title>SES — "));
            assert!(html.contains("@top-left{content:\"SES\""));
            assert!(html.contains("counter(pages)"));
            assert!(!html.contains("Dioxus"));
        }
        let sec = section_detail_html(&d, &r);
        assert!(sec.contains("<svg") && !sec.contains("Governing ratios") && !sec.contains("<h1>"));
        // A quote in the project name cannot break out of the CSS string.
        assert_eq!(page_boxes("a\"b").matches("\\\"").count(), 1);
    }
}
