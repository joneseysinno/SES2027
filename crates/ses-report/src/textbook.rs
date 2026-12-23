//! The audit textbook (ADR 0069): the most detailed print of a calculation.
//!
//! It is not a sign-off form. It is the full commentary behind the method,
//! from the method's book (`ses-book`): for each topic the idea, the
//! derivation, why SES does it this way, assumptions, limits and how to
//! check it by hand, with the sources it rests on (code provisions and the
//! office's textbooks). Under each topic sit the pictures it explains and
//! the sheet's own worked steps, with SES's re-check of the printed
//! arithmetic, as a worked example in this calculation's numbers.
//!
//! Every point a reader can verify has a box. A box is ticked when the
//! graph holds an agreeing mark for it (the textbook page records them);
//! the print shows who and when, a disagreement with its note, and a mark
//! made against older text as stale. Steps no topic explains yet are
//! listed at the end with paper boxes, so nothing the sheet computes is
//! left out.

use std::fmt::Write;

use serde_json::Value;
use ses_book::{BookView, CheckState, CheckView, Part, TopicView};
use ses_calc::Governing;
use ses_calc::schema::Schema;
use ses_calc::sketch::View;
use ses_calc::work::{Work, WorkStep};

use crate::doc::{Meta, Pictures, Report, beside, num, step_html};
use crate::math::{expr_html, text_html};
use crate::svg::view_html;
use crate::verify::{Recheck, recheck};
use crate::esc;

/// Everything the textbook reads.
pub struct Textbook<'a> {
    pub meta: &'a Meta,
    /// The method's book with its marks; `None` when none is written yet.
    pub book: Option<&'a BookView>,
    pub schema: Option<&'a Schema>,
    pub value: &'a Value,
    pub views: &'a [View],
    pub steps: &'a [WorkStep],
    /// The pictures and tables of `steps`, by step number.
    pub work: Option<&'a Work>,
    pub governing: &'a [Governing],
    pub passes: Option<bool>,
    pub warnings: &'a [String],
}

/// Whether step `s` is explained by a topic that names `prefixes`.
pub fn step_matches(s: &WorkStep, prefixes: &[String]) -> bool {
    prefixes.iter().any(|p| !p.is_empty() && s.title.starts_with(p.as_str()))
}

/// The textbook as one printable HTML document.
pub fn textbook_html(t: &Textbook) -> String {
    let mut r = Report::new("Audit textbook", t.meta);
    if !t.governing.is_empty() {
        r.h2("Results this commentary explains");
        r.verdict(t.passes, "");
        r.ratios(t.governing);
    }
    r.raw(&format!(r#"<div class="book">{}</div>"#, commentary(t)));
    if let Some(schema) = t.schema {
        r.page_break();
        r.inputs(schema, t.value, t.views);
    }
    r.raw(&format!(r#"<div class="book">{}</div>"#, sources_html(t)));
    r.notes("Notes on the sheet", t.warnings);
    r.finish()
}

/// How much of the book is checked, then every topic with the steps it
/// explains worked under it, then the steps no topic explains.
pub fn commentary(t: &Textbook) -> String {
    let mut h = String::new();
    let rechecks: Vec<Vec<Recheck>> = t.steps.iter().map(|s| recheck(&s.subst, &s.result)).collect();
    h.push_str(r#"<h2>Audit of the calculator</h2><p>This is the full commentary behind the calculation: the theory, the derivation of each equation, why SES does it this way, and where the science comes from. Under each topic the calculation's own numbers are worked through as an example. Each source, derivation and example is checked by two different engineers, who tick it in SES once they have read the source and agree. The boxes below show who had ticked what when this copy was made.</p>"#);
    match t.book {
        Some(b) => {
            let _ = write!(
                h,
                r#"<div class="banner {}">{}</div>"#,
                if b.audited() { "ok" } else { "warn" },
                esc(&b.progress()),
            );
        }
        None => h.push_str(r#"<div class="banner warn">The commentary for this calculator is not written yet. Every worked step is listed below with its references and boxes to tick on paper.</div>"#),
    }
    h.push_str(&legend());
    let mut pictures = Pictures::default();
    let mut used = vec![false; t.steps.len()];
    if let Some(b) = t.book {
        if !b.intro.is_empty() {
            h.push_str("<h2>About this calculation</h2>");
            h.push_str(&prose_html(&b.intro));
        }
        h.push_str(r#"<h2>Contents</h2><ol class="toc">"#);
        for tp in &b.topics {
            let _ = write!(h, "<li>{}</li>", esc(&tp.title));
        }
        h.push_str("</ol>");
        for (n, tp) in b.topics.iter().enumerate() {
            h.push_str(&topic_html(n + 1, tp, t, &rechecks, &mut used, &mut pictures));
        }
    }
    let rest: Vec<usize> = (0..t.steps.len()).filter(|k| !used[*k]).collect();
    if !rest.is_empty() {
        h.push_str(r#"<div class="pb"></div><h2>Worked steps without commentary yet</h2><p>Each step with the code references it prints. Check that the equation is the one the reference gives, and that the arithmetic follows.</p>"#);
        for k in rest {
            h.push_str(&step_block(t, k, &rechecks[k], &mut pictures));
            h.push_str(&paper_boxes(&["Equation agrees with the cited reference", "Arithmetic and units"]));
        }
    }
    h
}

/// The textbooks and code provisions the book rests on.
pub fn sources_html(t: &Textbook) -> String {
    let Some(b) = t.book else { return String::new() };
    let mut h = String::from("<h2>Sources</h2>");
    if !b.sources.is_empty() {
        h.push_str("<h3>Textbooks</h3><ul class=\"src\">");
        for s in &b.sources {
            let _ = write!(h, "<li><b>{}</b>, {}. {}</li>", esc(&s.title), esc(&s.by), esc(&s.note));
        }
        h.push_str("</ul><p class=\"muted\">Textbook locations are chapters or named tables only. A location marked <i>verify</i> has not been checked against the office copy yet.</p>");
    }
    let mut codes: Vec<&str> =
        b.topics.iter().flat_map(|t| &t.checks).filter(|c| c.kind == "code").map(|c| c.label.as_str()).collect();
    codes.sort();
    codes.dedup();
    if !codes.is_empty() {
        h.push_str("<h3>Code provisions</h3><ul class=\"src\">");
        for c in codes {
            let _ = write!(h, "<li>{}</li>", esc(c));
        }
        h.push_str("</ul><p class=\"muted\">Titles are paraphrased in the code library. Open each on Analysis › Codes to compare with the printed standard.</p>");
    }
    h
}

/// Step `k` with its re-check and the pictures and tables it works from.
fn step_block(t: &Textbook, k: usize, rc: &[Recheck], pictures: &mut Pictures) -> String {
    let s = &t.steps[k];
    let own = t.work.map(|w| pictures.of_step(w, &s.number(k))).unwrap_or_default();
    let step = format!("{}{}{}", step_html(k, s), recheck_html(rc), own.pointer);
    format!("{}{}", beside(&step, &own.figures, 1), own.tables)
}

fn legend() -> String {
    r#"<p class="legend"><span class="bx ok">✓</span> two engineers agree &nbsp; <span class="bx half">1</span> one engineer agrees, a second is needed &nbsp; <span class="bx bad">✗</span> does not agree (see note) &nbsp; <span class="bx stale">!</span> ticked against older text: check again &nbsp; <span class="bx"></span> not yet checked</p>"#.into()
}

fn topic_html(n: usize, tp: &TopicView, t: &Textbook, rechecks: &[Vec<Recheck>], used: &mut [bool], pictures: &mut Pictures) -> String {
    let mut h = String::new();
    let _ = write!(h, r#"<div class="topic"><h2>{n}. {}</h2>"#, esc(&tp.title));
    if !tp.eqs.is_empty() {
        h.push_str(r#"<div class="mx keyeq">"#);
        for e in &tp.eqs {
            let _ = write!(h, "<div>{}</div>", expr_html(e));
        }
        h.push_str("</div>");
    }
    for p in &tp.parts {
        h.push_str(&part_html(p));
    }
    for id in &tp.views {
        if let Some(v) = t.views.iter().find(|v| &v.id == id) {
            h.push_str(&view_html(v));
        }
    }
    let mine: Vec<usize> = (0..t.steps.len()).filter(|k| step_matches(&t.steps[*k], &tp.steps)).collect();
    if !mine.is_empty() {
        h.push_str(r#"<h3>Worked example: this calculation's numbers</h3>"#);
        for k in mine {
            used[k] = true;
            h.push_str(&step_block(t, k, &rechecks[k], pictures));
        }
    }
    h.push_str(&checks_html(&tp.checks));
    h.push_str("</div>");
    h
}

fn part_html(p: &Part) -> String {
    format!(r#"<h3>{}</h3>{}"#, esc(ses_book::parse::heading(&p.kind)), prose_html(&p.text))
}

/// Book text: paragraphs, `- ` lists, and indented lines as equations.
pub fn prose_html(text: &str) -> String {
    let mut h = String::new();
    for para in text.split("\n\n") {
        let mut list = false;
        let mut open_p = false;
        for line in para.lines() {
            if let Some(item) = line.strip_prefix("- ") {
                if open_p {
                    h.push_str("</p>");
                    open_p = false;
                }
                if !list {
                    h.push_str("<ul>");
                    list = true;
                }
                let _ = write!(h, "<li>{}</li>", esc(item));
                continue;
            }
            if list {
                h.push_str("</ul>");
                list = false;
            }
            if line.starts_with(' ') {
                if open_p {
                    h.push_str("</p>");
                    open_p = false;
                }
                let _ = write!(h, r#"<div class="mx deq">{}</div>"#, equation_line(line.trim()));
            } else {
                if !open_p {
                    h.push_str("<p>");
                    open_p = true;
                } else {
                    h.push(' ');
                }
                h.push_str(&subscripts(&esc(line)));
            }
        }
        if list {
            h.push_str("</ul>");
        }
        if open_p {
            h.push_str("</p>");
        }
    }
    h
}

/// One derivation line: equations set apart by three or more spaces, with
/// joining words ("so", "and") and trailing commas kept as plain text.
fn equation_line(line: &str) -> String {
    let mut out = String::new();
    let mut segs: Vec<&str> = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.find("   ") {
        segs.push(&rest[..i]);
        rest = rest[i..].trim_start();
    }
    segs.push(rest);
    for (k, seg) in segs.iter().enumerate() {
        let seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        if k > 0 {
            out.push_str(r#"<span class="gap"></span>"#);
        }
        let (body, tail) = match seg.strip_suffix(',').or_else(|| seg.strip_suffix(';')) {
            Some(b) => (b.trim_end(), &seg[b.len()..]),
            None => (seg, ""),
        };
        let wordy = body.split_whitespace().count() <= 2 && body.chars().all(|c| c.is_ascii_alphabetic() || c == ' ');
        if wordy {
            let _ = write!(out, "<i>{}</i>", esc(body));
        } else if body.starts_with('(') && body.ends_with(')') && body.contains(' ') && !body.contains('=') {
            // A unit note: "(psf × ft = lb/ft)" reads as text.
            out.push_str(&esc(body));
        } else {
            out.push_str(&expr_html(body));
        }
        out.push_str(&esc(tail));
    }
    out
}

/// `P_i` → P<sub>i</sub> in escaped prose.
fn subscripts(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let cs: Vec<char> = s.chars().collect();
    let mut k = 0;
    while k < cs.len() {
        let c = cs[k];
        if c == '_' && k > 0 && cs[k - 1].is_alphabetic() && k + 1 < cs.len() && cs[k + 1].is_alphanumeric() {
            let mut j = k + 1;
            while j < cs.len() && (cs[j].is_alphanumeric() || cs[j] == ',') && !(cs[j] == ',' && (j + 1 >= cs.len() || !cs[j + 1].is_alphanumeric())) {
                j += 1;
            }
            out.push_str("<sub>");
            out.extend(&cs[k + 1..j]);
            out.push_str("</sub>");
            k = j;
            continue;
        }
        out.push(c);
        k += 1;
    }
    out
}

fn recheck_html(rc: &[Recheck]) -> String {
    let mut h = String::new();
    for x in rc {
        let _ = write!(
            h,
            r#"<div class="verify {}">SES re-check: {}{} → {} (printed {}){}{}</div>"#,
            if x.agrees { "agree" } else { "differ" },
            if x.lhs.is_empty() { String::new() } else { format!("{} = ", text_html(&x.lhs)) },
            text_html(&x.expr),
            num(x.computed),
            esc(&x.printed),
            x.note.as_ref().map(|n| format!(", unit change left unwritten: {}", esc(n))).unwrap_or_default(),
            if x.agrees { " ✓" } else { " ✗ does not follow" }
        );
    }
    h
}

fn when(at: u64) -> String {
    // Days since 1970 → y-m-d (civil from days, Howard Hinnant's algorithm).
    let z = (at / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y}-{m:02}-{d:02}")
}

/// The verification table of a topic.
pub fn checks_html(checks: &[CheckView]) -> String {
    if checks.is_empty() {
        return String::new();
    }
    let mut h = String::from(r#"<table class="vt"><thead><tr><th class="bxc"></th><th>Verify</th><th>It should support</th><th>Marked</th></tr></thead><tbody>"#);
    for c in checks {
        let (cls, mark) = match c.state() {
            CheckState::Open => ("", ""),
            CheckState::Once => ("half", "1"),
            CheckState::Verified => ("ok", "✓"),
            CheckState::Disputed => ("bad", "✗"),
            CheckState::Stale => ("stale", "!"),
        };
        let who = c
            .marks
            .iter()
            .map(|m| {
                let what = match (m.state.as_str(), m.stale) {
                    (_, true) => " (text changed since)".to_string(),
                    ("agrees", _) if m.note.is_empty() => String::new(),
                    ("agrees", _) => format!(": {}", esc(&m.note)),
                    _ => format!(" does not agree: {}", esc(&m.note)),
                };
                format!("{} {}{what}", esc(&m.by), when(m.at))
            })
            .collect::<Vec<_>>()
            .join("<br>");
        let _ = write!(
            h,
            r#"<tr><td class="bxc"><span class="bx {cls}">{mark}</span></td><td>{}{}</td><td>{}</td><td>{who}</td></tr>"#,
            esc(&c.label),
            if c.verify_loc { r#" <i class="vl">verify location</i>"# } else { "" },
            esc(&c.claim),
        );
    }
    h.push_str("</tbody></table>");
    h
}

fn paper_boxes(items: &[&str]) -> String {
    let mut h = String::from(r#"<table class="vt"><tbody>"#);
    for q in items {
        let _ = write!(h, r#"<tr><td class="bxc"><span class="bx"></span></td><td>{}</td><td style="width:40%">Initials, date, note</td></tr>"#, esc(q));
    }
    h.push_str("</tbody></table>");
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_book::{MarkView, TopicView};

    #[test]
    fn prints_topics_examples_marks_and_leftover_steps() {
        let steps = vec![
            WorkStep::new("Bending, D + L", "fb = M / S", "fb = 1200 × 12 / 21.4", "fb = 673 psi"),
            WorkStep::new("Wrong on purpose", "x = a b", "x = 2 × 3", "x = 7"),
        ];
        let tp = TopicView {
            key: "bending".into(),
            title: "Bending stress".into(),
            steps: vec!["Bending".into()],
            eqs: vec!["fb = M / S".into()],
            parts: vec![Part { kind: "derivation".into(), text: "Sections stay plane:\n    σ = M y / I\n- one\n- two".into() }],
            checks: vec![
                CheckView { point: "cite:1".into(), kind: "code".into(), label: "NDS 2024 3.3, Flexure".into(), claim: "fb = M/S".into(), marks: vec!(MarkView { person: None, by: "aj".into(), at: 1_765_800_000, state: "agrees".into(), stale: false, note: String::new() }), ..Default::default() },
                CheckView { point: "cite:2".into(), kind: "book".into(), label: "Breyer, Ch. 6".into(), verify_loc: true, marks: vec!(MarkView { person: None, by: "aj".into(), at: 1, state: "agrees".into(), stale: true, note: String::new() }), ..Default::default() },
                CheckView { point: "example".into(), kind: "example".into(), label: "Worked example".into(), ..Default::default() },
            ],
            ..Default::default()
        };
        let book = BookView { method: "m".into(), title: "B".into(), intro: "About.".into(), topics: vec![tp], points: 3, verified: 1, stale: 1, ..Default::default() };
        let meta = Meta { title: "Header H1".into(), ..Default::default() };
        let html = textbook_html(&Textbook {
            meta: &meta,
            book: Some(&book),
            schema: None,
            value: &Value::Null,
            views: &[],
            steps: &steps,
            work: None,
            governing: &[Governing::ratio("Bending", 0.8)],
            passes: Some(true),
            warnings: &[],
        });
        assert!(html.contains("Audit textbook") && html.contains("1. Bending stress"));
        assert!(html.contains("1 of 3 points checked by two engineers") && html.contains("1 to check again"));
        assert!(html.contains("aj 2025-12-15"), "mark date");
        assert!(html.contains("verify location"));
        assert!(html.contains("Worked example: this calculation"));
        assert!(html.contains("Worked steps without commentary yet") && html.contains("does not follow"));
        assert!(html.contains("<li>one</li>") && html.contains("deq"));
        assert_eq!(subscripts("loads P_i at a_i."), "loads P<sub>i</sub> at a<sub>i</sub>.");
        let eq = equation_line("R_A = P b / L,   M = P a b / L   so   x = 1");
        assert!(eq.contains("<i>so</i>") && eq.matches("gap").count() == 3, "{eq}");
        assert_eq!(html.matches("<table").count(), html.matches("</table>").count());
        assert_eq!(html.matches("<div").count(), html.matches("</div>").count());
        assert_eq!(html.matches("<ul").count(), html.matches("</ul>").count());
        assert_eq!(html.matches("<p>").count() + html.matches("<p ").count(), html.matches("</p>").count());
    }

    #[test]
    fn without_a_book_every_step_gets_paper_boxes() {
        let steps = vec![WorkStep::new("Soil pressure", "p = K γ H", "p = 0.364 × 110 × 9.50", "p = 380 psf")];
        let html = textbook_html(&Textbook {
            meta: &Meta::default(),
            book: None,
            schema: None,
            value: &Value::Null,
            views: &[],
            steps: &steps,
            work: None,
            governing: &[],
            passes: None,
            warnings: &[],
        });
        assert!(html.contains("not written yet") && html.contains("Soil pressure"));
        assert!(html.contains("Equation agrees with the cited reference"));
    }
}
