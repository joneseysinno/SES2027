//! The calculation report every analysis sheet prints: one builder, one
//! look. A sheet adds its own result tables between the shared parts.

use std::fmt::Write;

use serde_json::Value;
use ses_calc::Governing;
use ses_calc::schema::{InUse, InputSpec, Kind, Schema};
use ses_calc::sketch::View;
use ses_calc::work::{CheckRow, Work, WorkStep};
use ses_figure::Page;

use crate::math::{MATH_CSS, equations_html, text_html};
use crate::style::{BOOK_CSS, REPORT_CSS};
use crate::svg::{view_html, view_html_for};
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
    /// The sheet still holds the values it opened with (ADR 0166): the page
    /// says so and gives no verdict.
    pub example: bool,
}

/// One printable document under construction.
pub struct Report {
    h: String,
    /// Where each `h2` starts and what it says, to take the parts apart.
    heads: Vec<(usize, String)>,
    after: String,
    example: bool,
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
        let mut r = Report { h, heads: Vec::new(), after: String::new(), example: meta.example };
        if meta.example {
            r.banner("warn", &format!("EXAMPLE VALUES. {}", ses_calc::example::EXAMPLE_NOTE));
        }
        r
    }

    /// What `build` adds, taken apart at its headings: (title, HTML). A
    /// sheet's own tables become nodes of its result graph this way
    /// (ADR 0132). Text before the first heading has an empty title.
    pub fn parts(build: impl FnOnce(&mut Report)) -> Vec<(String, String)> {
        let mut r = Report { h: String::new(), heads: Vec::new(), after: String::new(), example: false };
        build(&mut r);
        let mut out = Vec::new();
        let first = r.heads.first().map_or(r.h.len(), |h| h.0);
        if first > 0 {
            out.push((String::new(), r.h[..first].to_string()));
        }
        for (k, (at, title)) in r.heads.iter().enumerate() {
            let end = r.heads.get(k + 1).map_or(r.h.len(), |n| n.0);
            let head = format!("<h2>{}</h2>", esc(title));
            out.push((title.clone(), r.h[at + head.len()..end].to_string()));
        }
        out
    }

    /// Adds a class to the page box.
    pub(crate) fn page_class(&mut self, class: &str) {
        self.h = self.h.replacen(r#"<div class="page">"#, &format!(r#"<div class="page {class}">"#), 1);
    }

    /// HTML after the page box (a script).
    pub(crate) fn after(&mut self, html: &str) {
        self.after.push_str(html);
    }

    /// Pass, fail, or nothing to say.
    pub fn verdict(&mut self, passes: Option<bool>, text: &str) -> &mut Self {
        let (cls, word) = match passes {
            _ if self.example => ("warn", "NO VERDICT, EXAMPLE VALUES"),
            Some(true) => ("ok", "PASSES"),
            Some(false) => ("bad", "FAILS"),
            None => ("warn", "SEE CHECKS"),
        };
        let _ = write!(self.h, r#"<div class="banner {cls}">{word}{}{}</div>"#, if text.is_empty() { "" } else { ": " }, esc(text));
        self
    }

    /// No verdict to give: a value the checks need is missing.
    pub fn not_complete(&mut self, why: &str) -> &mut Self {
        let _ = write!(self.h, r#"<div class="banner bad">NO PASS: {}</div>"#, esc(why));
        self
    }

    pub fn banner(&mut self, tone: &str, text: &str) -> &mut Self {
        let _ = write!(self.h, r#"<div class="banner {}">{}</div>"#, esc(tone), text_html(text));
        self
    }

    pub fn h2(&mut self, title: &str) -> &mut Self {
        self.heads.push((self.h.len(), title.to_string()));
        let _ = write!(self.h, "<h2>{}</h2>", esc(title));
        self
    }

    pub(crate) fn h3(&mut self, title: &str) -> &mut Self {
        let _ = write!(self.h, "<h3>{}</h3>", esc(title));
        self
    }

    /// What `build` writes, without a page round it.
    pub(crate) fn fragment(build: impl FnOnce(&mut Report)) -> String {
        let mut r = Report { h: String::new(), heads: Vec::new(), after: String::new(), example: false };
        build(&mut r);
        r.h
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

    /// Every check with its demand, its capacity, the combination that
    /// governs and the clause (ADR 0148).
    pub fn checks(&mut self, rows: &[CheckRow]) -> &mut Self {
        if rows.is_empty() {
            return self;
        }
        self.h2("Checks");
        self.h.push_str(r#"<table><thead><tr><th>Check</th><th class="r">Demand</th><th class="r">Capacity</th><th class="r">Ratio</th><th></th><th>Governs</th><th>Code</th></tr></thead><tbody>"#);
        for c in rows {
            let ok = c.ratio <= 1.0 + 1e-9;
            let side = |sym: &str, v: f64| format!("{} = {} {}", text_html(sym), esc(&checked(v, &c.unit)), esc(&c.unit));
            let _ = write!(
                self.h,
                r#"<tr><td>{}</td><td class="r">{}</td><td class="r">{}</td><td class="r">{:.2}</td><td class="{}">{}</td><td>{}</td><td>{}</td></tr>"#,
                esc(&c.label),
                side(&c.demand_sym, c.demand),
                side(&c.capacity_sym, c.capacity),
                c.ratio,
                if ok { "ok" } else { "ng" },
                if ok { "OK" } else { "NG" },
                esc(&c.at),
                esc(&c.code),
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

    /// A step's table; a last row called "Sum" is set apart.
    pub(crate) fn step_table(&mut self, t: &ses_calc::work::StepTable) -> &mut Self {
        let head: Vec<&str> = t.head.iter().map(String::as_str).collect();
        let sum = t.rows.last().filter(|r| r.first().is_some_and(|c| c == "Sum")).map(|_| t.rows.len() - 1);
        self.table(&head, &t.rows, sum)
    }

    /// A table of words: what, value, and where it comes from.
    pub fn texts<const N: usize>(&mut self, head: &[&str; N], rows: &[[String; N]]) -> &mut Self {
        self.h.push_str(r#"<table class="kv"><thead><tr>"#);
        for c in head {
            let _ = write!(self.h, "<th>{}</th>", esc(c));
        }
        self.h.push_str("</tr></thead><tbody>");
        for r in rows {
            self.h.push_str("<tr>");
            for c in r {
                let _ = write!(self.h, "<td>{}</td>", text_html(c));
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
        self.inputs_with(schema, value, views, &std::collections::BTreeMap::new(), &[])
    }

    /// [`Self::inputs`], with the expression each number was worked from
    /// printed under it (`= L/2 + 3"`): the paper trail of how the engineer
    /// got the number (EngineerInput plan, 2026-12-21). An input left blank
    /// prints the value `in_use` for it and where that comes from.
    pub fn inputs_with(
        &mut self,
        schema: &Schema,
        value: &Value,
        views: &[View],
        exprs: &std::collections::BTreeMap<String, String>,
        in_use: &[InUse],
    ) -> &mut Self {
        self.inputs_beside(schema, value, views, exprs, in_use, None)
    }

    /// [`Self::inputs_with`] in two columns, without the pictures `drawn`
    /// names: the worked steps draw those, beside the step that uses them.
    pub(crate) fn inputs_beside(
        &mut self,
        schema: &Schema,
        value: &Value,
        views: &[View],
        exprs: &std::collections::BTreeMap<String, String>,
        in_use: &[InUse],
        drawn: Option<&std::collections::BTreeSet<String>>,
    ) -> &mut Self {
        self.h2("Inputs");
        if schema.groups.is_empty() {
            // A method whose form is hand-built: list the stored input as it is.
            // Its loads read better as the table they were typed in.
            let loads: Vec<String> = schema.loads.iter().map(|l| l.path.trim_start_matches('/').replace('/', ".")).collect();
            let rows: Vec<_> = flat_inputs(value).into_iter().filter(|(k, _)| !loads.iter().any(|l| k.starts_with(&format!("{l}[")))).collect();
            self.kv(&rows);
            return self.loads(schema, value);
        }
        if drawn.is_some() {
            self.h.push_str(r#"<div class="inputs2">"#);
        }
        for g in schema.groups.iter().filter(|g| g.applies(value)) {
            // Where the method says what a blank box means, one it says
            // nothing about has no part in this sheet.
            let idle = |i: &InputSpec| {
                matches!(i.kind, Kind::Number { optional: true, .. })
                    && !in_use.is_empty()
                    && value.pointer(&i.path).is_none_or(Value::is_null)
                    && !in_use.iter().any(|u| u.path == i.path)
            };
            let rows: Vec<&InputSpec> = schema.in_group(&g.id).filter(|i| i.applies(value) && !idle(i)).collect();
            let pic = g.report.as_ref().or(g.view.as_ref()).filter(|id| drawn.is_none_or(|d| !d.contains(*id))).and_then(|id| views.iter().find(|v| &v.id == id));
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
                        esc(&used_value(spec, value.pointer(&spec.path), in_use)),
                        worked
                    );
                }
                self.h.push_str("</tbody></table>");
            }
            for spec in rows.iter().filter(|i| matches!(i.kind, Kind::Table { .. })) {
                let _ = write!(self.h, r#"<div class="across">{}</div>"#, table_input_html(spec, value.pointer(&spec.path)));
            }
        }
        if drawn.is_some() {
            self.h.push_str("</div>");
        }
        self.loads(schema, value)
    }

    /// The load tables of the input, as they were typed.
    fn loads(&mut self, schema: &Schema, value: &Value) -> &mut Self {
        for list in &schema.loads {
            self.h.push_str(&load_list_html(list, value));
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

    /// The detailed results: every step beside the pictures it works from
    /// (AGENTS.md rule 19), a part of the calculation at a time, then the
    /// tables that open its steps. A picture shared by several steps prints
    /// at the first and is pointed to by number everywhere.
    pub fn detailed_steps(&mut self, work: &Work) -> &mut Self {
        if work.steps.is_empty() {
            return self;
        }
        self.h2("Calculation, step by step");
        let mut pictures = Pictures::default();
        let mut k = 0;
        while k < work.steps.len() {
            let group = &work.steps[k].group;
            let end = work.steps[k..].iter().position(|s| s.group != *group).map_or(work.steps.len(), |n| k + n);
            if !group.is_empty() {
                let _ = write!(self.h, "<h3>{}</h3>", esc(group));
            }
            let (mut steps, mut figs, mut tables) = (String::new(), String::new(), String::new());
            for (j, s) in work.steps.iter().enumerate().take(end).skip(k) {
                let p = pictures.of_step(work, &s.number(j));
                steps.push_str(&step_html(j, s));
                steps.push_str(&p.pointer);
                figs.push_str(&p.figures);
                tables.push_str(&p.tables);
            }
            self.h.push_str(&beside(&steps, &figs, end - k));
            self.h.push_str(&tables);
            k = end;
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
        let _ = write!(self.h, "</div>{}</body></html>", self.after);
        self.h
    }
}

/// The tables and pictures that belong to steps, each printed once: a
/// picture shared by several steps prints at the first and is pointed to by
/// number after that.
#[derive(Default)]
pub(crate) struct Pictures {
    printed: Vec<(String, usize)>,
}

/// What goes with one step.
#[derive(Default)]
pub(crate) struct StepExtras {
    /// Its pictures not printed yet, laid out for half a page.
    pub figures: String,
    /// Its tables, for the whole width.
    pub tables: String,
    /// "Figures 3, 7", new ones and ones already printed.
    pub pointer: String,
}

/// Steps in one column and their pictures in the other. No pictures: the
/// steps fill both.
pub(crate) fn beside(steps: &str, figures: &str, count: usize) -> String {
    if figures.is_empty() {
        format!(r#"<div class="{}">{steps}</div>"#, if count > 1 { "steps2" } else { "steps1" })
    } else {
        format!(r#"<div class="beside"><div>{steps}</div><div>{figures}</div></div>"#)
    }
}

/// Half the page's width, px.
pub(crate) const HALF: Page = Page { width: 340.0, height: 330.0, hold: None, to_scale: false };

impl Pictures {
    pub(crate) fn of_step(&mut self, work: &Work, n: &str) -> StepExtras {
        let mut out = StepExtras::default();
        let mut r = Report { h: String::new(), heads: Vec::new(), after: String::new(), example: false };
        for t in work.tables.iter().filter(|t| t.steps.iter().any(|s| s == n)) {
            let _ = write!(r.h, r#"<div class="opened"><p class="figcap">Step {}: {}</p>"#, esc(n), esc(&t.title));
            r.step_table(t);
            r.h.push_str("</div>");
        }
        out.tables = r.h;
        let mut named = Vec::new();
        for v in work.figures_for(n) {
            let key = format!("{}\u{1}{}", v.id, v.title);
            if let Some((_, fig)) = self.printed.iter().find(|(id, _)| *id == key) {
                named.push(fig.to_string());
                continue;
            }
            let drawn = view_html_for(v, &HALF);
            if drawn.is_empty() {
                continue;
            }
            let fig = self.printed.len() + 1;
            self.printed.push((key, fig));
            named.push(fig.to_string());
            let _ = write!(out.figures, r#"<div class="figbox"><p class="figcap">Figure {fig}</p>{drawn}</div>"#);
        }
        if !named.is_empty() {
            out.pointer = format!(r#"<p class="figs-of">{} {}</p>"#, if named.len() > 1 { "Figures" } else { "Figure" }, named.join(", "));
        }
        out
    }
}

/// A step's title without the name of the part it sits under, which is
/// printed over it.
pub fn own_title(s: &WorkStep) -> &str {
    s.title.strip_prefix(s.group.as_str()).and_then(|t| t.strip_prefix(", ")).filter(|_| !s.group.is_empty()).unwrap_or(&s.title)
}

/// A demand or capacity: whole for stresses and forces, decimals for
/// lengths.
fn checked(v: f64, unit: &str) -> String {
    match unit {
        "in" => format!("{v:.3}"),
        _ if v.abs() >= 100.0 => num(v.round()),
        _ => num((v * 100.0).round() / 100.0),
    }
}

/// One step as a boxed block: number, title, references, equations, check.
pub fn step_html(index: usize, s: &WorkStep) -> String {
    let mut h = String::new();
    let _ = write!(
        h,
        r#"<div class="step"><h3><span class="num">{}</span>{}</h3>"#,
        esc(&s.number(index)),
        esc(own_title(s))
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

/// [`shown_value`], or for an input left blank the value in use for it:
/// "1.15 (NDS Table 2.3.2, snow)". A value typed over the method's prints
/// both.
fn used_value(spec: &InputSpec, v: Option<&Value>, in_use: &[InUse]) -> String {
    let Some(u) = in_use.iter().find(|u| u.path == spec.path) else { return shown_value(spec, v) };
    let unit = if let Kind::Number { unit, .. } = &spec.kind { unit.as_str() } else { "" };
    let own = format!("{} {unit}", num((u.value * 1e4).round() / 1e4)).trim().to_string();
    if v.is_none_or(Value::is_null) {
        format!("{own} ({})", u.why)
    } else if u.set_aside.is_empty() {
        format!("{} (set by the engineer; {own} from {})", shown_value(spec, v), u.why)
    } else {
        format!("{own} ({}); {} was {} and is not used", u.why, shown_value(spec, v), u.set_aside)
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

/// One row of a load list. A row saved before loads had several types keeps
/// its name in `title` and one amount in `kind` and `value`.
fn typed_row(v: &Value) -> Option<ses_calc::loads::TypedLoad> {
    let mut l: ses_calc::loads::TypedLoad = serde_json::from_value(v.clone()).ok()?;
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    if l.label.is_empty() {
        l.label = text("title").into();
    }
    if let (true, Some(x)) = (l.cases.is_empty(), v.get("value").and_then(Value::as_f64)) {
        let load = match text("kind") {
            "RoofLive" => "roof_live".to_string(),
            k => k.to_lowercase(),
        };
        if !load.is_empty() {
            let unit = match l.place.as_str() {
                "WallTop" => "plf",
                "Backfill" => "psf",
                _ => "",
            };
            l.cases = vec![ses_calc::loads::CaseAmount::new(&load, x, unit)];
        }
    }
    Some(l)
}

/// A load table as it was typed: each load, its magnitudes by type, its
/// width and where it acts. Empty when there are no loads.
pub fn load_list_html(list: &ses_calc::loads::LoadList, value: &Value) -> String {
    use ses_calc::loads::TypedLoad;
    let rows: Vec<TypedLoad> = value.pointer(&list.path).and_then(Value::as_array).map(|v| v.iter().filter_map(typed_row).collect()).unwrap_or_default();
    if rows.is_empty() {
        return String::new();
    }
    let short = |id: &str| list.columns.iter().find(|c| c.id == id).map(|c| c.label.clone()).unwrap_or_else(|| id.replace('_', " "));
    let unit_of = |id: &str| list.columns.iter().find(|c| c.id == id).map(|c| c.unit.clone()).unwrap_or_default();
    let mut h = format!(
        r#"<p class="muted">{}</p><table><thead><tr><th class="n">#</th><th>Load</th><th>Magnitude</th><th>Width, ft</th><th>Acts</th></tr></thead><tbody>"#,
        esc(&list.label)
    );
    for (k, l) in rows.iter().enumerate() {
        let amounts: Vec<String> = l
            .cases
            .iter()
            .filter(|c| c.value != 0.0 || c.to.is_some_and(|t| t != 0.0))
            .map(|c| {
                let unit = if c.unit.is_empty() { unit_of(&c.load) } else { c.unit.clone() };
                let to = c.to.map(|t| format!(" to {}", num(t))).unwrap_or_default();
                format!("{} {}{to} {unit}", short(&c.load), num(c.value))
            })
            .collect();
        let width = match (l.width_ft, l.width_to_ft) {
            (_, Some(t)) => format!("{} to {}", num(l.width_ft), num(t)),
            (w, None) if w == 0.0 => "—".into(),
            (w, None) => num(w),
        };
        let mut acts: Vec<String> = Vec::new();
        match l.place.as_str() {
            "" => {}
            "WallTop" => acts.push("on the wall top".into()),
            "Backfill" => acts.push("on the backfill".into()),
            other => acts.push(other.into()),
        }
        if let Some(x) = l.x_ft {
            acts.push(format!("at {} ft", num(x)));
        }
        match (l.from_ft, l.to_ft) {
            (Some(a), Some(b)) => acts.push(format!("{} to {} ft", num(a), num(b))),
            (Some(a), None) => acts.push(format!("from {} ft", num(a))),
            (None, Some(b)) => acts.push(format!("to {} ft", num(b))),
            (None, None) => {}
        }
        if let Some(z) = l.height_ft {
            acts.push(if list.runs { format!("over {} ft", num(z)) } else { format!("{} ft up", num(z)) });
        }
        let _ = write!(
            h,
            r#"<tr><td class="n">{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            k + 1,
            esc(if l.label.trim().is_empty() { "—" } else { &l.label }),
            esc(&if amounts.is_empty() { "none".to_string() } else { amounts.join(", ") }),
            esc(&width),
            esc(&if acts.is_empty() { "everywhere".to_string() } else { acts.join(", ") }),
        );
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
    fn the_typed_loads_print_with_the_inputs() {
        use ses_calc::loads::LoadList;
        let schema = Schema { loads: vec![LoadList::new("/loads", "Loads", "", &[("dead", "D"), ("live", "L")])], ..Schema::default() };
        let value = serde_json::json!({"b": 3, "loads": [
            {"label": "Floor", "width_ft": 7.0, "cases": [{"load": "dead", "value": 15.0, "unit": "psf"}, {"load": "live", "value": 40.0, "unit": "psf"}]},
            {"label": "Post", "x_ft": 2.5, "cases": [{"load": "dead", "value": 900.0, "unit": "lb"}]},
        ]});
        let mut r = Report::new("Calculation", &Meta::default());
        r.inputs(&schema, &value, &[]);
        let html = r.finish();
        assert!(html.contains("D 15 psf, L 40 psf") && html.contains("at 2.5 ft"), "{html}");
        assert!(!html.contains("loads[0]"), "once, as a table");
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
        r.inputs_with(&schema, &value, &[], &exprs, &[]);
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
