//! The electronic audit (ADR 0148): what a computer can check of a sheet,
//! checked every time it is shown or printed, and written down line by
//! line so an engineer checks only what is left.
//!
//! It is not the two engineers' audit (ADR 0132), and never says so. It
//! reads the sheet as printed: works the printed arithmetic again, divides
//! the checks again, compares the numbers a method found a second way,
//! looks every citation up in the code library, and lists which inputs the
//! engineer replaced. The record and the inputs together are also a
//! file ([`file`]), so a program can run the sheet again years later and
//! compare.

use std::fmt::Write;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::doc::{num, worst_each};
use crate::esc;
use crate::slice::Sheet;
use crate::verify::recheck;

/// How a line came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Finding {
    /// Checked, and it agrees.
    Agrees,
    /// Checked, and it does not.
    Differs,
    /// An engineer has to look: a computer cannot settle it.
    Look,
}

/// One thing checked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub what: String,
    pub finding: Finding,
    pub detail: String,
}

/// The record of one run of one sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub sheet: String,
    /// Id and version ("wood.beam 6.2.0").
    pub method: String,
    pub fingerprint: String,
    pub passes: Option<bool>,
    pub lines: Vec<Line>,
}

impl Record {
    pub fn count(&self, f: Finding) -> usize {
        self.lines.iter().filter(|l| l.finding == f).count()
    }

    /// Nothing checked came out different.
    pub fn agrees(&self) -> bool {
        self.count(Finding::Differs) == 0
    }

    /// One line for the calc package's page.
    pub fn short(&self) -> String {
        let n = self.count(Finding::Agrees);
        match self.count(Finding::Differs) {
            0 => format!("Electronic audit: {n} of {n} automatic checks agree"),
            d => format!("Electronic audit: {d} of {} automatic checks DO NOT AGREE", n + d),
        }
    }
}

/// Audits the sheet.
pub fn record(s: &Sheet) -> Record {
    let mut lines = Vec::new();
    let mut line = |what: &str, ok: bool, detail: String| {
        lines.push(Line { what: what.into(), finding: if ok { Finding::Agrees } else { Finding::Differs }, detail });
    };

    // The arithmetic, read back from what is printed.
    let (mut read, mut wrong) = (0, Vec::new());
    for (k, st) in s.work.steps.iter().enumerate() {
        for r in recheck(&st.subst, &st.result) {
            read += 1;
            if !r.agrees {
                wrong.push(format!("step {}: {} gives {:.4}, printed {}", st.number(k), r.expr, r.computed, r.printed));
            }
        }
    }
    if read > 0 {
        let steps = s.work.steps.len();
        line(
            "Printed arithmetic",
            wrong.is_empty(),
            if wrong.is_empty() { format!("{read} equations in {steps} steps read back from the page and worked again") } else { wrong.join("; ") },
        );
    }

    // Demand over capacity, and the verdict they add up to.
    for c in &s.work.checks {
        let again = if c.capacity > 0.0 { c.demand / c.capacity } else { f64::INFINITY };
        let same = again == c.ratio || (again - c.ratio).abs() <= 1e-6 * again.abs().max(1.0);
        line(&format!("Ratio, {}", c.label), same, format!("{} / {} {} = {:.4}, sheet {:.4}", num(c.demand), num(c.capacity), c.unit, again, c.ratio));
    }
    let worst = worst_each(s.governing);
    if let (Some(passes), false) = (s.passes, worst.is_empty()) {
        let all = worst.iter().all(|g| g.ok);
        let honest = worst.iter().all(|g| g.ok == (g.ratio <= 1.0 + 1e-9));
        // A sheet may fail for a limit that is not a ratio; it may never
        // pass over a check that fails.
        line(
            "Verdict",
            honest && (all || !passes),
            format!("{} of {} checks at 1.00 or less, sheet {}", worst.iter().filter(|g| g.ok).count(), worst.len(), if passes { "passes" } else { "fails" }),
        );
    }

    // The same number by another method.
    for x in &s.work.second {
        line(
            &x.what,
            x.agrees(),
            format!("sheet {}, {} by {} (within {:.2}%)", short(x.sheet, &x.unit), short(x.again, &x.unit), x.by, x.within * 100.0),
        );
    }

    // Free bodies kept as data close.
    let bodies = s.work.figures.iter().filter(|f| f.body.as_ref().is_some_and(|b| b.balanced)).count();
    if bodies > 0 {
        let open = s.work.open_bodies();
        line("Free bodies", open.is_empty(), if open.is_empty() { format!("ΣFx, ΣFy and ΣM are zero on {bodies}") } else { open.join("; ") });
    }

    // Every step says what it is, and every citation is in the library.
    if !s.work.steps.is_empty() {
        let missing = s.work.incomplete_steps();
        line(
            "Complete steps",
            missing.is_empty(),
            if missing.is_empty() { "every step prints its equation, the numbers in it and the answer".into() } else { format!("no equation, numbers or answer: {}", missing.join(", ")) },
        );
        let mut cited: Vec<&str> = s.work.steps.iter().flat_map(|x| &x.refs).map(String::as_str).collect();
        cited.sort();
        cited.dedup();
        let known: Vec<(&str, bool)> = cited.iter().filter_map(|c| in_library(c).map(|ok| (*c, ok))).collect();
        let lost: Vec<&str> = known.iter().filter(|k| !k.1).map(|k| k.0).collect();
        if !known.is_empty() {
            line(
                "Code citations",
                lost.is_empty(),
                if lost.is_empty() { format!("{} provisions found in the code library", known.len()) } else { format!("not in the code library: {}", lost.join("; ")) },
            );
        }
        let other = cited.len() - known.len();
        if other > 0 {
            lines.push(Line { what: "Other sources".into(), finding: Finding::Look, detail: format!("{other} cited sources are outside the code library: read them") });
        }
    }

    // What is the engineer's and what is the calculator's.
    let typed = |p: &str| s.input.pointer(p).is_some_and(|v| !v.is_null());
    let own: Vec<String> = s
        .in_use
        .iter()
        .filter(|u| typed(&u.path))
        .map(|u| {
            let label = s.schema.and_then(|x| x.input(&u.path)).map_or(u.path.clone(), |x| x.label.clone());
            format!("{label} {} instead of {} ({})", s.input.pointer(&u.path).and_then(Value::as_f64).map_or("—".into(), num), num(u.value), u.why)
        })
        .collect();
    if !s.in_use.is_empty() {
        if own.is_empty() {
            lines.push(Line { what: "Values replaced".into(), finding: Finding::Agrees, detail: format!("none: all {} open values are the code's or the calculator's own", s.in_use.len()) });
        } else {
            lines.push(Line { what: "Values replaced".into(), finding: Finding::Look, detail: own.join("; ") });
        }
    }
    if !s.warnings.is_empty() {
        lines.push(Line { what: "Notes on the sheet".into(), finding: Finding::Look, detail: format!("{} to read, under Notes", s.warnings.len()) });
    }
    lines.push(Line {
        what: "Loads, spans and the model".into(),
        finding: Finding::Look,
        detail: "only an engineer can say the inputs match the building".into(),
    });
    if let Some(b) = s.book {
        lines.push(Line { what: "Two engineers on the method".into(), finding: if b.audited() { Finding::Agrees } else { Finding::Look }, detail: b.progress() });
    }
    Record { sheet: s.meta.title.clone(), method: s.meta.method_id.clone(), fingerprint: s.meta.fingerprint.clone(), passes: s.passes, lines }
}

/// A number with as many decimals as its size needs.
fn short(x: f64, unit: &str) -> String {
    let v = if x.abs() >= 1000.0 {
        num(x.round())
    } else if x.abs() >= 10.0 {
        format!("{x:.1}")
    } else {
        format!("{x:.4}")
    };
    format!("{v} {unit}").trim().to_string()
}

/// Whether a printed reference ("NDS 2024 3.4.3 — Shear design") is in the
/// code library. A listed item ("11.8.1.1(b)") is found by its section and
/// commentary ("R11.8.3.1") by the section it is about. `None`: it names no
/// edition the library has.
fn in_library(cited: &str) -> Option<bool> {
    let bare = cited.split(" — ").next().unwrap_or(cited).trim();
    let cat = ses_codes::catalog();
    let ed = cat.editions.iter().filter(|e| bare.starts_with(&format!("{} ", e.id))).max_by_key(|e| e.id.len())?;
    let loc = bare[ed.id.len()..].trim().trim_start_matches('§').trim_end_matches("(?)").trim_end_matches('?').trim();
    let mut tries = vec![loc];
    while let Some((up, _)) = tries[tries.len() - 1].strip_suffix(')').and_then(|t| t.rsplit_once('(')) {
        tries.push(up.trim());
    }
    if let Some(section) = tries[tries.len() - 1].strip_prefix('R').filter(|t| t.starts_with(|c: char| c.is_ascii_digit())) {
        tries.push(section);
    }
    Some(tries.iter().any(|t| ed.provision(t).is_some()))
}

/// The record as a table.
pub fn html(r: &Record) -> String {
    let mut h = String::new();
    let look = r.count(Finding::Look);
    let _ = write!(
        h,
        r#"<div class="banner {}">{}{}</div><table class="audit"><thead><tr><th>Checked</th><th>Finding</th><th>How</th></tr></thead><tbody>"#,
        if r.agrees() { "ok" } else { "bad" },
        esc(&r.short()),
        if look > 0 { format!("; {look} left for an engineer") } else { String::new() }
    );
    for l in &r.lines {
        let (cls, word) = match l.finding {
            Finding::Agrees => ("ok", "Agrees"),
            Finding::Differs => ("ng", "DIFFERS"),
            Finding::Look => ("look", "Engineer"),
        };
        let _ = write!(h, r#"<tr><td>{}</td><td class="{cls}">{word}</td><td>{}</td></tr>"#, esc(&l.what), esc(&l.detail));
    }
    h.push_str("</tbody></table>");
    let print = if r.fingerprint.is_empty() { String::new() } else { format!(" Input fingerprint {}.", esc(&r.fingerprint)) };
    let _ = write!(
        h,
        r#"<p class="muted">Run by {} each time this page is made.{print} It checks the working, not the engineering: it does not replace the engineer's review or the two engineers who audit the method.</p>"#,
        esc(&r.method)
    );
    h
}

/// The record with the inputs it is about, as a file (JSON). `example`: the
/// inputs are the ones the sheet opened with.
pub fn file(r: &Record, input: &Value, example: bool) -> String {
    serde_json::to_string_pretty(&serde_json::json!({ "audit": r, "input": input, "example": example })).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Meta;
    use ses_calc::Governing;
    use ses_calc::work::{CheckRow, SecondLook, Work, WorkStep};

    fn work() -> Work {
        Work {
            steps: vec![WorkStep { refs: vec!["NDS 2024 3.4.3 — Shear design at supports".into()], ..WorkStep::new("Shear", "V = w·L", "V = 2 × 3", "V = 6 lb") }],
            checks: vec![CheckRow { label: "Shear".into(), demand: 60.0, capacity: 100.0, ratio: 0.6, ..Default::default() }],
            second: vec![SecondLook { what: "Reaction".into(), by: "stiffness".into(), sheet: 100.0, again: 100.1, unit: "lb".into(), within: 0.005 }],
            ..Default::default()
        }
    }

    fn run(work: &Work, governing: &[Governing], passes: bool) -> Record {
        let (meta, none) = (Meta::default(), Default::default());
        record(&Sheet { meta: &meta, governing, passes: Some(passes), own: &[], schedules: &[], options: None, schema: None, input: &Value::Null, exprs: &none, in_use: &[], views: &[], work, warnings: &[], book: None })
    }

    fn differs(r: &Record) -> Vec<&str> {
        r.lines.iter().filter(|l| l.finding == Finding::Differs).map(|l| l.what.as_str()).collect()
    }

    #[test]
    fn a_sound_sheet_agrees_and_leaves_the_engineering_to_the_engineer() {
        let r = run(&work(), &[Governing::ratio("Shear", 0.6)], true);
        assert!(r.agrees(), "{:?}", r.lines);
        assert!(r.lines.iter().any(|l| l.what == "Code citations" && l.finding == Finding::Agrees));
        assert!(r.count(Finding::Look) >= 1);
    }

    #[test]
    fn each_kind_of_slip_is_found() {
        let ok = [Governing::ratio("Shear", 0.6)];
        let mut w = work();
        w.steps[0].result = "V = 7 lb".into();
        assert_eq!(differs(&run(&w, &ok, true)), ["Printed arithmetic"]);
        let mut w = work();
        w.checks[0].ratio = 0.5;
        assert_eq!(differs(&run(&w, &ok, true)), ["Ratio, Shear"]);
        let mut w = work();
        w.second[0].again = 120.0;
        assert_eq!(differs(&run(&w, &ok, true)), ["Reaction"]);
        let mut w = work();
        w.steps[0].refs = vec!["NDS 2024 99.9".into()];
        assert_eq!(differs(&run(&w, &ok, true)), ["Code citations"]);
        assert_eq!(differs(&run(&work(), &[Governing::ratio("Shear", 1.2)], true)), ["Verdict"]);
    }

    #[test]
    fn a_listed_item_and_commentary_are_found_by_their_section() {
        assert_eq!(in_library("NDS 2024 3.4.3.1(a) — Uniform loads"), Some(true));
        assert_eq!(in_library("NDS 2024 R3.4.3 ?"), Some(true));
        assert_eq!(in_library("NDS 2024 99.9(a)"), Some(false));
        assert_eq!(in_library("the maker's catalog"), None);
    }

    #[test]
    fn the_file_reads_back_with_its_inputs() {
        let r = run(&work(), &[], true);
        let v: Value = serde_json::from_str(&file(&r, &serde_json::json!({ "span": 6 }), false)).unwrap();
        assert_eq!(serde_json::from_value::<Record>(v["audit"].clone()).unwrap(), r);
        assert_eq!(v["input"]["span"], 6);
    }
}
