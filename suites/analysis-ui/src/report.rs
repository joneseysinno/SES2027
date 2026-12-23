//! Every analysis sheet prints through here: the calculation report and the
//! audit textbook share one look (`ses_report`), one header block, one inputs
//! section built from the method's schema, and one worked-steps section.
//! A sheet adds only its own result tables.

use serde_json::Value;
use ses_calc::schema::Schema;
use ses_calc::sketch::View;
use ses_calc::work::{Work, WorkStep};
use ses_calc::{Governing, Method, Outcome, fingerprint};
use ses_report::{Meta, OptionSheet, Report, Textbook, textbook_html};
use suite_analysis::dto::BookView;

/// What a sheet hands to its report and audit sheet.
#[derive(Clone, PartialEq)]
pub struct SheetDoc {
    pub title: String,
    pub method_name: String,
    /// The method's id (`wood.beam`): its textbook's key.
    pub method: String,
    /// Id and version, as printed (`wood.beam 2.0.0`).
    pub method_id: String,
    pub engineer: String,
    pub fingerprint: String,
    pub schema: Option<Schema>,
    pub input: Value,
    pub views: Vec<View>,
    pub governing: Vec<Governing>,
    pub passes: Option<bool>,
    pub steps: Vec<WorkStep>,
    /// The method's steps with their pictures and key results, for the
    /// summary and detailed levels (ADR 0078). Empty: `steps`, no pictures.
    pub work: Work,
    pub warnings: Vec<String>,
    /// Inputs read from the project: path and where from.
    pub linked: Vec<(String, String)>,
    /// Expressions the numbers were worked from, by path (printed under
    /// each input).
    pub exprs: std::collections::BTreeMap<String, String>,
    /// The sheet's own member and the ones ticked beside it on the sizing
    /// table, each worked in full (ADR 0131). None on a sheet with no choice.
    pub options: Option<(OptionSheet, Vec<OptionSheet>)>,
}

impl SheetDoc {
    /// A sheet's document for `method` at `input`. Schema, views and the
    /// fingerprint come from the method, so every sheet prints them alike.
    pub fn new(method: &dyn Method, title: &str, input: Value) -> SheetDoc {
        let views = method.views(&input);
        let mut views = views;
        if let Some(sk) = method.sketch(&input) {
            views.insert(0, View { id: "sketch".into(), title: "Drawing".into(), sketch: sk });
        }
        SheetDoc {
            title: title.to_string(),
            method_name: method.name().to_string(),
            method: method.id().to_string(),
            method_id: format!("{} {}", method.id(), method.version()),
            engineer: String::new(),
            fingerprint: fingerprint(method.id(), method.version(), &input, &Default::default()),
            // A method with a hand-built form still lists its stored inputs.
            schema: Some(method.schema().unwrap_or_default()),
            input,
            views,
            // The page's expressions, when it keeps them.
            exprs: dioxus::prelude::try_consume_context::<ses_calc_ui::ExprStore>()
                .map(|s| {
                    use dioxus::prelude::*;
                    s.exprs.peek().clone()
                })
                .unwrap_or_default(),
            governing: Vec::new(),
            passes: None,
            steps: Vec::new(),
            work: Work::default(),
            warnings: Vec::new(),
            linked: Vec::new(),
            options: None,
        }
    }

    pub fn governing(mut self, g: Vec<Governing>, passes: Option<bool>) -> Self {
        self.governing = g;
        self.passes = passes.or_else(|| (!self.governing.is_empty()).then(|| self.governing.iter().all(|g| g.ok)));
        self
    }

    pub fn steps(mut self, steps: Vec<WorkStep>) -> Self {
        self.steps = steps;
        self
    }

    /// The method's own steps, pictures and key results for this run.
    pub fn work_from(mut self, method: &dyn Method, result: &Value) -> Self {
        self.work = method.work(&self.input, &Outcome::new(result.clone()));
        self
    }

    /// What the detailed level prints: the method's work, or the sheet's
    /// steps when the method has none.
    fn detail_work(&self) -> Work {
        if self.work.steps.is_empty() {
            Work { steps: self.steps.clone(), ..self.work.clone() }
        } else {
            self.work.clone()
        }
    }

    pub fn warnings(mut self, w: Vec<String>) -> Self {
        self.warnings = w;
        self
    }

    pub fn linked(mut self, l: Vec<(String, String)>) -> Self {
        self.linked = l;
        self
    }

    pub fn engineer(mut self, name: &str) -> Self {
        self.engineer = name.to_string();
        self
    }

    /// The options ticked on the sizing table, printed at every level.
    pub fn options(mut self, own: OptionSheet, options: Vec<OptionSheet>) -> Self {
        self.options = Some((own, options));
        self
    }

    fn meta(&self) -> Meta {
        Meta {
            title: self.title.clone(),
            project: String::new(),
            method: self.method_name.clone(),
            method_id: self.method_id.clone(),
            engineer: self.engineer.clone(),
            date: ses_ui::today(),
            sheet: String::new(),
            fingerprint: self.fingerprint.clone(),
        }
    }

    /// The calculation report: verdict, governing checks, the sheet's own
    /// results (`body`), inputs with their pictures, steps, notes.
    pub fn report(&self, body: impl FnOnce(&mut Report)) -> String {
        let mut r = Report::new("Calculation", &self.meta());
        let verdict = self
            .governing
            .iter()
            .filter(|g| !g.ok)
            .map(|g| g.label.clone())
            .collect::<Vec<_>>()
            .join(", ");
        r.verdict(self.passes, &if verdict.is_empty() { String::new() } else { format!("not satisfied: {verdict}") });
        r.ratios(&self.governing);
        body(&mut r);
        if let Some((own, options)) = &self.options {
            r.options_report(own, options);
        }
        if let Some(schema) = &self.schema {
            r.inputs_with(schema, &self.input, &self.views, &self.exprs);
        } else {
            for v in &self.views {
                r.figure(v);
            }
        }
        r.steps(&self.steps);
        r.notes("Notes", &self.warnings);
        r.finish()
    }

    /// Level 1, the short summary: one page if it can be. Verdict, the worst
    /// ratio of each check, the key results and one picture.
    pub fn summary(&self) -> String {
        let mut r = Report::new("Summary", &self.meta());
        r.raw(r#"<div class="summary">"#);
        r.verdict(self.passes, &self.failing());
        r.ratios(&ses_report::worst_each(&self.governing));
        let key: Vec<(String, String)> =
            self.work.key.iter().take(ses_calc::work::SUMMARY_KEY_ROWS).cloned().collect();
        r.key_results(&key);
        if let Some((own, options)) = &self.options {
            r.options_summary(own, options);
        }
        let pic = self.work.figures.first().map(|f| &f.view).or_else(|| self.views.first());
        if let Some(v) = pic {
            r.figure(v);
        }
        if !self.warnings.is_empty() {
            r.para(&format!(
                "{} note(s) on the intermediate report. Every step is worked, with its pictures, in the detailed results.",
                self.warnings.len()
            ));
        }
        r.raw("</div>");
        r.finish()
    }

    /// Level 3, the detailed results: inputs with their pictures, then every
    /// step with the free body or diagram it works from, then notes.
    pub fn detailed(&self) -> String {
        let mut r = Report::new("Detailed results", &self.meta());
        r.verdict(self.passes, &self.failing());
        r.ratios(&self.governing);
        if let Some((own, options)) = &self.options {
            r.options_summary(own, options);
        }
        if let Some(schema) = &self.schema {
            r.inputs_with(schema, &self.input, &self.views, &self.exprs);
        }
        r.detailed_steps(&self.detail_work());
        if let Some((_, options)) = &self.options {
            r.options_detailed(options);
        }
        r.notes("Notes", &self.warnings);
        r.finish()
    }

    fn failing(&self) -> String {
        let verdict = self
            .governing
            .iter()
            .filter(|g| !g.ok)
            .map(|g| g.label.clone())
            .collect::<Vec<_>>()
            .join(", ");
        if verdict.is_empty() { String::new() } else { format!("not satisfied: {verdict}") }
    }

    /// The audit textbook: the method's book (with its marks) around this
    /// sheet's own worked steps. `None`: no book yet, steps only.
    pub fn textbook(&self, book: Option<&BookView>) -> String {
        textbook_html(&Textbook {
            meta: &self.meta(),
            book,
            schema: self.schema.as_ref(),
            value: &self.input,
            views: &self.views,
            steps: &self.steps,
            governing: &self.governing,
            passes: self.passes,
            warnings: &self.warnings,
        })
    }
}

/// Steps of the shared `ses_check::Step` shape.
pub fn work_steps(steps: &[ses_check::Step]) -> Vec<WorkStep> {
    steps.iter().map(WorkStep::from).collect()
}
