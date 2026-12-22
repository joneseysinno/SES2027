//! The calculation report every analysis sheet prints: one builder, one
//! look. A sheet adds its own result tables between the shared parts.

use std::fmt::Write;

use serde_json::Value;
use ses_calc::Governing;
use ses_calc::schema::{InputSpec, Kind, Schema};
use ses_calc::sketch::View;
use ses_calc::work::{Work, WorkStep};

use crate::math::{MATH_CSS, equations_html, text_html};
use crate::style::{BOOK_CSS, REPORT_CSS};
use crate::svg::view_html;
use crate::{esc, pct};

/// Who, what and which version: the block at the top of every page set.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meta {
    /// The calculation's own title ("Garage header B-2").
    pub title: String,
    pub project: String,
    /// What the method is ("Wood beam / header, NDS 2024 ASD").
    pub method: String,
    /// Method id and version ("wood.beam 1.0.0").
    pub method_id: String,
    pub engineer: String,
    pub date: String,
    /// Sheet or calc number, if any.
    pub sheet: String,
    /// Hash of method, version and inputs: what exactly was printed.
    pub fingerprint: String,
}

/// One printable document under construction.
pub struct Report {
    h: String,
}

impl Report {
    /// Opens a document. `kind` names it ("Calculation", "Audit textbook").
    pub fn new(kind: &str, meta: &Meta) -> Report {
        let mut h = String::with_capacity(64 * 1024);
        let title = if meta.title.trim().is_empty() { "Untitled calculation" } else { meta.title.trim() };
        let doc_name = format!("{title} — {kind}");
        let _ = write!(
            h,
            r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>SES — {}</title><style>{REPORT_CSS}{MATH_CSS}{BOOK_CSS}{}</style></head><body><div class="page">"#,
            esc(&doc_name),
            page_boxes(&doc_name)
        );
        let _ = write!(h, "<h1>{}</h1>", esc(title));
        let sub = [meta.method.as_str(), kind]
            .iter()
            .filter(|s| !s.trim().is_empty())
            .map(|s| esc(s))
            .collect::<Vec<_>>()
            .join(" — ");
        let _ = write!(h, r#"<p class="sub">{sub}</p>"#);
        let cell = |k: &str, v: &str| {
            format!("<div><b>{k}</b>{}</div>", esc(if v.trim().is_empty() { "—" } else { v }))
        };
        let short_fp: String = meta.fingerprint.chars().take(12).collect();
        let _ = write!(
            h,
            r#"<div class="meta">{}{}{}{}{}{}{}{}</div>"#,
            cell("Project", &meta.project),
            cell("Engineer", &meta.engineer),
            cell("Date", &meta.date),
            cell("Sheet", &meta.sheet),
            cell("Method", &meta.method_id),
            cell("Input fingerprint", &short_fp),
            cell("Checked by", ""),
            cell("Date checked", ""),
        );
        Report { h }
    }

    /// Pass, fail, or nothing to say.
    pub fn verdict(&mut self, passes: Option<bool>, text: &str) -> &mut Self {
        let (cls, word) = match passes {
            Some(true) => ("ok", "PASSES"),
            Some(false) => ("bad", "FAILS"),
            None => ("warn", "SEE CHECKS"),
        };
        let _ = write!(self.h, r#"<div class="banner {cls}">{word}{}{}</div>"#, if text.is_empty() { "" } else { ": " }, esc(text));
        self
    }

    pub fn banner(&mut self, tone: &str, text: &str) -> &mut Self {
        let _ = write!(self.h, r#"<div class="banner {}">{}</div>"#, esc(tone), text_html(text));
        self
    }

    pub fn h2(&mut self, title: &str) -> &mut Self {
        let _ = write!(self.h, "<h2>{}</h2>", esc(title));
        self
    }

    /// Text already escaped or built by this crate.
    pub fn raw(&mut self, html: &str) -> &mut Self {
        self.h.push_str(html);
        self
    }

    pub fn para(&mut self, text: &str) -> &mut Self {
        let _ = write!(self.h, r#"<p class="muted">{}</p>"#, text_html(text));
        self
    }

    /// Governing ratios, worst of each label.
    pub fn ratios(&mut self, governing: &[Governing]) -> &mut Self {
        if governing.is_empty() {
            return self;
        }
        self.h2("Governing checks");
        self.h.push_str(r#"<table><thead><tr><th>Check</th><th class="r">Demand / capacity</th><th></th></tr></thead><tbody>"#);
        for g in worst_each(governing) {
            let _ = write!(
                self.h,
                r#"<tr><td>{}</td><td class="r">{}</td><td class="{}">{}</td></tr>"#,
                esc(&g.label),
                pct(g.ratio),
                if g.ok { "ok" } else { "ng" },
                if g.ok { "OK" } else { "NG" }
            );
        }
        self.h.push_str("</tbody></table>");
        self
    }

    /// Two columns: what, value.
    pub fn kv(&mut self, rows: &[(String, String)]) -> &mut Self {
        if rows.is_empty() {
            return self;
        }
        self.h.push_str(r#"<table class="kv"><tbody>"#);
        for (k, v) in rows {
            let _ = write!(self.h, "<tr><td>{}</td><td>{}</td></tr>", esc(k), text_html(v));
        }
        self.h.push_str("</tbody></table>");
        self
    }

    /// A table: the first column left, the rest right-aligned numbers.
    /// `strong` marks a row (the governing one).
    pub fn table(&mut self, head: &[&str], rows: &[Vec<String>], strong: Option<usize>) -> &mut Self {
        self.h.push_str("<table><thead><tr>");
        for (k, c) in head.iter().enumerate() {
            let _ = write!(self.h, "<th{}>{}</th>", if k > 0 { r#" class="r""# } else { "" }, esc(c));
        }
        self.h.push_str("</tr></thead><tbody>");
        for (i, r) in rows.iter().enumerate() {
            let _ = write!(self.h, "<tr{}>", if Some(i) == strong { r#" class="gov""# } else { "" });
            for (k, c) in r.iter().enumerate() {
                let _ = write!(self.h, "<td{}>{}</td>", if k > 0 { r#" class="r""# } else { "" }, esc(c));
            }
            self.h.push_str("</tr>");
        }
        self.h.push_str("</tbody></table>");
        self
    }

    pub fn figure(&mut self, view: &View) -> &mut Self {
        self.h.push_str(&view_html(view));
        self
    }

    /// Every input, by its form group, each group with its picture.
    pub fn inputs(&mut self, schema: &Schema, value: &Value, views: &[View]) -> &mut Self {
        self.inputs_with(schema, value, views, &std::collections::BTreeMap::new())
    }

    /// [`Self::inputs`], with the expression each number was worked from
    /// printed under it (`= L/2 + 3"`): the paper trail of how the engineer
    /// got the number (EngineerInput plan, 2026-12-21).
    pub fn inputs_with(
        &mut self,
        schema: &Schema,
        value: &Value,
        views: &[View],
        exprs: &std::collections::BTreeMap<String, String>,
    ) -> &mut Self {
        self.h2("Inputs");
        if schema.groups.is_empty() {
            // A method whose form is hand-built: list the stored input as it is.
            let rows = flat_inputs(value);
            return self.kv(&rows);
        }
        for g in schema.groups.iter().filter(|g| g.applies(value)) {
            let rows: Vec<&InputSpec> = schema.in_group(&g.id).filter(|i| i.applies(value)).collect();
            let pic = g.report.as_ref().or(g.view.as_ref()).and_then(|id| views.iter().find(|v| &v.id == id));
            if rows.is_empty() && pic.is_none() {
                continue;
            }
            let _ = write!(self.h, "<h3>{}</h3>", esc(&g.label));
            if let Some(v) = pic {
                self.h.push_str(&view_html(v));
            }
            let simple: Vec<&&InputSpec> = rows.iter().filter(|i| !matches!(i.kind, Kind::Table { .. })).collect();
            if !simple.is_empty() {
                self.h.push_str(r#"<table class="kv"><tbody>"#);
                for spec in simple {
                    let worked = match exprs.get(&spec.path) {
                        Some(e) => format!(
                            r#"<br><span class="fx">= {}</span>"#,
                            esc(&e.replace(" - ", " \u{2212} "))
                        ),
                        None => String::new(),
                    };
                    let _ = write!(
                        self.h,
                        "<tr><td>{}</td><td>{}{}</td></tr>",
                        esc(&label_of(spec)),
                        esc(&shown_value(spec, value.pointer(&spec.path))),
                        worked
                    );
                }
                self.h.push_str("</tbody></table>");
            }
            for spec in rows.iter().filter(|i| matches!(i.kind, Kind::Table { .. })) {
                self.h.push_str(&table_input_html(spec, value.pointer(&spec.path)));
            }
        }
        self
    }

    /// The worked steps, typeset, with their references and checks.
    pub fn steps(&mut self, steps: &[WorkStep]) -> &mut Self {
        if steps.is_empty() {
            return self;
        }
        self.h2("Calculation");
        let mut group = String::new();
        for (k, s) in steps.iter().enumerate() {
            if !s.group.is_empty() && s.group != group {
                group = s.group.clone();
                let _ = write!(self.h, "<h3>{}</h3>", esc(&group));
            }
            self.h.push_str(&step_html(k, s));
        }
        self
    }

    /// The detailed results: every step, each followed by the pictures that
    /// belong to it. A picture shared by several steps prints at the first
    /// and is pointed to by number after that.
    pub fn detailed_steps(&mut self, work: &Work) -> &mut Self {
        if work.steps.is_empty() {
            return self;
        }
        self.h2("Calculation, step by step");
        let mut printed: Vec<(String, usize)> = Vec::new();
        let mut group = String::new();
        for (k, s) in work.steps.iter().enumerate() {
            if !s.group.is_empty() && s.group != group {
                group = s.group.clone();
                let _ = write!(self.h, "<h3>{}</h3>", esc(&group));
            }
            self.h.push_str(r#"<div class="detail">"#);
            self.h.push_str(&step_html(k, s));
            let n = s.number(k);
            for t in work.tables.iter().filter(|t| t.steps.contains(&n)) {
                let _ = write!(self.h, r#"<p class="figcap">{}</p>"#, esc(&t.title));
                let head: Vec<&str> = t.head.iter().map(String::as_str).collect();
                self.table(&head, &t.rows, None);
            }
            let mut seen = Vec::new();
            for v in work.figures_for(&n) {
                let key = format!("{}\u{1}{}", v.id, v.title);
                if let Some((_, fig)) = printed.iter().find(|(id, _)| *id == key) {
                    seen.push(format!("Figure {fig} ({})", v.title));
                    continue;
                }
                let fig = printed.len() + 1;
                printed.push((key, fig));
                let _ = write!(self.h, r#"<p class="figcap">Figure {fig}</p>"#);
                self.h.push_str(&view_html(v));
            }
            if !seen.is_empty() {
                let _ = write!(self.h, r#"<p class="figcap">See {}.</p>"#, esc(&seen.join(", ")));
            }
            self.h.push_str("</div>");
        }
        self
    }

    /// The summary's few key results, two columns.
    pub fn key_results(&mut self, rows: &[(String, String)]) -> &mut Self {
        if rows.is_empty() {
            return self;
        }
        self.h2("Key results");
        self.kv(rows)
    }

    pub fn notes(&mut self, title: &str, notes: &[String]) -> &mut Self {
        if notes.is_empty() {
            return self;
        }
        self.h2(title);
        self.h.push_str(r#"<ul class="warn">"#);
        for n in notes {
            let _ = write!(self.h, "<li>{}</li>", text_html(n));
        }
        self.h.push_str("</ul>");
        self
    }

    /// Starts the next part on a new page.
    pub fn page_break(&mut self) -> &mut Self {
        self.h.push_str(r#"<div class="pb"></div>"#);
        self
    }

    pub fn finish(mut self) -> String {
        self.h.push_str("</div></body></html>");
        self.h
    }
}

/// One step as a boxed block: number, title, references, equations, check.
pub fn step_html(index: usize, s: &WorkStep) -> String {
    let mut h = String::new();
    let _ = write!(
        h,
        r#"<div class="step"><h3><span class="num">{}</span>{}</h3>"#,
        esc(&s.number(index)),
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
    h.push_str("</div>");
    h
}

/// "Label, symbol".
pub fn label_of(spec: &InputSpec) -> String {
    match &spec.symbol {
        Some(s) => format!("{}, {s}", spec.label),
        None => spec.label.clone(),
    }
}

/// An input's value as it reads on paper: number with unit, the chosen
/// option's label, Yes/No.
pub fn shown_value(spec: &InputSpec, v: Option<&Value>) -> String {
    let v = v.unwrap_or(&Value::Null);
    match &spec.kind {
        Kind::Number { unit, optional, .. } => match v.as_f64() {
            Some(x) => format!("{} {unit}", num(x)).trim().to_string(),
            None if *optional => "default (method's value)".into(),
            None => "—".into(),
        },
        Kind::Choice { options } => options
            .iter()
            .find(|o| &o.value == v)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| match v {
                Value::Null => "—".into(),
                Value::String(s) => s.clone(),
                other => other.to_string(),
            }),
        Kind::Toggle => if v.as_bool().unwrap_or(false) { "Yes" } else { "No" }.into(),
        Kind::Text { .. } => v.as_str().filter(|s| !s.trim().is_empty()).unwrap_or("—").to_string(),
        Kind::Table { .. } => format!("{} rows", v.as_array().map(Vec::len).unwrap_or(0)),
    }
}

/// A table input as a small table of its rows.
pub fn table_input_html(spec: &InputSpec, v: Option<&Value>) -> String {
    let Kind::Table { columns, .. } = &spec.kind else {
        return String::new();
    };
    let rows = v.and_then(Value::as_array).cloned().unwrap_or_default();
    let mut h = format!(r#"<p class="muted">{}</p>"#, esc(&label_of(spec)));
    if rows.is_empty() {
        h.push_str(r#"<p class="muted">None.</p>"#);
        return h;
    }
    h.push_str("<table><thead><tr><th class=\"n\">#</th>");
    for c in columns {
        let unit = match &c.kind {
            Kind::Number { unit, .. } if !unit.is_empty() => format!(", {unit}"),
            _ => String::new(),
        };
        let _ = write!(h, "<th>{}{}</th>", esc(&c.label), esc(&unit));
    }
    h.push_str("</tr></thead><tbody>");
    for (k, r) in rows.iter().enumerate() {
        let _ = write!(h, "<tr><td class=\"n\">{}</td>", k + 1);
        for c in columns {
            let cell = r.pointer(&c.path);
            let text = match &c.kind {
                Kind::Number { .. } => cell.and_then(Value::as_f64).map(num).unwrap_or_else(|| "—".into()),
                _ => shown_value(c, cell),
            };
            let _ = write!(h, "<td>{}</td>", esc(&text));
        }
        h.push_str("</tr>");
    }
    h.push_str("</tbody></table>");
    h
}

/// A number as engineers print it: thousands separated, at most three
/// decimals, trailing zeros dropped, never "-0".
pub fn num(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let v = if v.abs() < 5e-4 { 0.0 } else { v };
    let s = format!("{:.3}", v.abs());
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let mut out = String::new();
    for (k, ch) in int.chars().enumerate() {
        if k > 0 && (int.len() - k) % 3 == 0 && int.len() > 4 {
            out.push(',');
        }
        out.push(ch);
    }
    if !frac.is_empty() {
        out.push('.');
        out.push_str(frac);
    }
    if v < 0.0 { format!("−{out}") } else { out }
}

/// The worst ratio of each label, in first-seen order.
pub fn worst_each(governing: &[Governing]) -> Vec<Governing> {
    let mut out: Vec<Governing> = Vec::new();
    for g in governing {
        match out.iter_mut().find(|o| o.label == g.label) {
            Some(o) if g.ratio > o.ratio => *o = g.clone(),
            Some(_) => {}
            None => out.push(g.clone()),
        }
    }
    out
}

/// Printed header and footer: "SES" and the document name at the top, page
/// numbers at the bottom (page margin boxes, which Chromium prints in place
/// of its own title-and-URL lines).
pub fn page_boxes(title: &str) -> String {
    let mut q = String::from("\"");
    for c in title.chars() {
        match c {
            '"' | '\\' => {
                q.push('\\');
                q.push(c);
            }
            '\n' | '\r' | '<' | '>' => q.push(' '),
            _ => q.push(c),
        }
    }
    q.push('"');
    format!(
        "@page{{@top-left{{content:\"SES\";font:600 8px Arial,sans-serif;color:#333}}@top-right{{content:{q};font:8px Arial,sans-serif;color:#333}}@bottom-left{{content:\"SES\";font:8px Arial,sans-serif;color:#555}}@bottom-right{{content:\"Page \" counter(page) \" of \" counter(pages);font:8px Arial,sans-serif;color:#555}}}}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_like_a_hand_calc() {
        assert_eq!(num(-0.0001), "0");
        assert_eq!(num(1805.0), "1805");
        assert_eq!(num(18050.0), "18,050");
        assert_eq!(num(0.3636), "0.364");
        assert_eq!(num(-12.5), "−12.5");
    }

    #[test]
    fn printed_inputs_show_the_expression_under_the_number() {
        use ses_calc::schema::{Group, InputSpec};
        use ses_calc::units::Dim;
        let schema = Schema {
            groups: vec![Group::new("g", "Opening")],
            inputs: vec![InputSpec::new("/opening_ft", "Opening", "g", Kind::number(Dim::Length, "ft"))],
            ..Schema::default()
        };
        let value = serde_json::json!({"opening_ft": 7.5});
        let exprs: std::collections::BTreeMap<String, String> =
            [("/opening_ft".to_string(), "8' - 6\"".to_string())].into_iter().collect();
        let mut r = Report::new("Calculation", &Meta::default());
        r.inputs_with(&schema, &value, &[], &exprs);
        let html = r.finish();
        assert!(html.contains("class=\"fx\""), "{html}");
        assert!(html.contains("8&#39; \u{2212} 6") || html.contains("8' \u{2212} 6"), "{html}");
    }
}

/// Every leaf of a stored input as (path, value), for a method that has not
/// described its inputs: `openings[0].width_ft` → `3.5`.
pub fn flat_inputs(value: &Value) -> Vec<(String, String)> {
    fn walk(prefix: &str, v: &Value, out: &mut Vec<(String, String)>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    let p = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                    walk(&p, x, out);
                }
            }
            Value::Array(a) if a.is_empty() => out.push((prefix.to_string(), "none".into())),
            Value::Array(a) => {
                for (k, x) in a.iter().enumerate() {
                    walk(&format!("{prefix}[{k}]"), x, out);
                }
            }
            Value::Null => out.push((prefix.to_string(), "—".into())),
            Value::Bool(b) => out.push((prefix.to_string(), if *b { "yes" } else { "no" }.into())),
            Value::Number(n) => out.push((prefix.to_string(), n.as_f64().map(num).unwrap_or_else(|| n.to_string()))),
            Value::String(s) => out.push((prefix.to_string(), if s.is_empty() { "—".into() } else { s.clone() })),
        }
    }
    let mut out = Vec::new();
    walk("", value, &mut out);
    out
}

#[cfg(test)]
mod flat_tests {
    use super::*;

    #[test]
    fn flattens_nested_input() {
        let v = serde_json::json!({"a": 1.5, "b": {"c": true}, "d": [{"e": "x"}], "f": []});
        let rows = flat_inputs(&v);
        assert!(rows.contains(&("a".into(), "1.5".into())));
        assert!(rows.contains(&("b.c".into(), "yes".into())));
        assert!(rows.contains(&("d[0].e".into(), "x".into())));
        assert!(rows.contains(&("f".into(), "none".into())));
    }
}
