//! What a sheet hands to its results page (ADR 0132): the parts of its
//! result graph. Every view of it, on screen and printed, is a slice of
//! this one document. Schema, pictures, steps and key results come from the
//! method; a sheet adds only its own result tables.

use std::sync::LazyLock;

use serde::Serialize;
use serde_json::Value;
use ses_calc::example::untouched_in_project;
use ses_calc::schema::Schema;
use ses_calc::sketch::View;
use ses_calc::work::{Work, WorkStep};
use ses_criteria::DesignCriteria;
use ses_calc::{Governing, Method, Outcome, fingerprint};
use ses_report::slice::Kind;
use ses_report::{Meta, OptionSheet, Report, ResultGraph, Sheet, Slice};
use suite_analysis::dto::BookView;

static METHODS: LazyLock<ses_calc::Registry> = LazyLock::new(ses_calcs::registry);

/// Whether a saved calculator sheet is still the example it opened as. A
/// criteria sheet never is: it starts empty.
pub fn is_example(calculator: &str, input: &Value) -> bool {
    !ses_criteria::is_criteria_sheet(calculator) && METHODS.get(calculator).is_some_and(|m| untouched_in_project(m.as_ref(), input))
}

/// Whether an engineer typed over a value the project started the sheet with.
pub fn start_changed(calculator: &str, was: &Value, now: &Value) -> bool {
    METHODS.get(calculator).is_some_and(|m| ses_calc::example::start_changed(m.as_ref(), was, now))
}

#[derive(Clone, PartialEq, Default)]
pub struct SheetDoc {
    pub title: String,
    pub method_name: String,
    /// The method's id (`wood.beam`): its textbook's key.
    pub method: String,
    /// Id and version, as printed (`wood.beam 2.0.0`).
    pub method_id: String,
    /// Code and name, for the title block.
    pub project: String,
    pub engineer: String,
    pub fingerprint: String,
    /// Nobody has typed on the sheet yet (ADR 0166).
    pub example: bool,
    pub schema: Option<Schema>,
    pub input: Value,
    pub views: Vec<View>,
    pub governing: Vec<Governing>,
    pub passes: Option<bool>,
    /// The method's steps with their pictures, and its key results.
    pub work: Work,
    /// The sheet's own result tables: title and HTML.
    pub own: Vec<(String, String)>,
    /// What gets built (a bar schedule), in the same form.
    pub schedules: Vec<(String, String)>,
    pub warnings: Vec<String>,
    /// Expressions the numbers were worked from, by path (printed under
    /// each input).
    pub exprs: std::collections::BTreeMap<String, String>,
    /// The value the method uses for each input left blank.
    pub in_use: Vec<ses_calc::schema::InUse>,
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
        // The page's expressions, when it keeps them.
        let exprs = dioxus::prelude::try_consume_context::<ses_calc_ui::ExprStore>()
            .map(|s| {
                use dioxus::prelude::*;
                s.exprs.peek().clone()
            })
            .unwrap_or_default();
        let own = dioxus::prelude::try_consume_context::<super::page_save::OwnValues>().is_some_and(|o| (o.0)());
        SheetDoc {
            example: !own && exprs.is_empty() && untouched_in_project(method, &input),
            title: title.to_string(),
            method_name: method.name().to_string(),
            method: method.id().to_string(),
            method_id: format!("{} {}", method.id(), method.version()),
            project: String::new(),
            engineer: String::new(),
            fingerprint: fingerprint(method.id(), method.version(), &input, &Default::default()),
            // A method with a hand-built form still lists its stored inputs.
            schema: Some(method.schema().unwrap_or_default()),
            in_use: method.in_use(&input),
            input,
            views,
            exprs,
            governing: Vec::new(),
            passes: None,
            work: Work::default(),
            own: Vec::new(),
            schedules: Vec::new(),
            warnings: Vec::new(),
            options: None,
        }
    }

    /// A design criteria sheet's document. Its values name their sources, so
    /// it lists no inputs of its own.
    pub fn criteria(id: &str, c: &DesignCriteria, engineer: &str) -> SheetDoc {
        let method = METHODS.get(id).expect("every criteria sheet is a method");
        let (name, version) = (method.name().to_string(), method.version());
        let input = serde_json::to_value(c).unwrap_or_default();
        let mut d = SheetDoc {
            title: name.clone(),
            method_name: name,
            method: id.to_string(),
            method_id: format!("{id} {version}"),
            fingerprint: fingerprint(id, version, &input, &Default::default()),
            input,
            ..Default::default()
        };
        if let Some(Ok(w)) = ses_criteria::criteria_work(id, c) {
            d = d.own(|r| ses_report::criteria::tables(r, &w));
            d.views = w.views;
            d.work = w.work;
            d.warnings = w.notes;
        }
        d.engineer(engineer)
    }

    /// For a page whose document is not the input as typed.
    pub fn example(mut self, on: bool) -> Self {
        self.example = on;
        self
    }

    pub fn governing(mut self, g: Vec<Governing>, passes: Option<bool>) -> Self {
        self.governing = g;
        self.passes = passes.or_else(|| (!self.governing.is_empty()).then(|| self.governing.iter().all(|g| g.ok)));
        self
    }

    /// The method's steps, pictures and key results for this run. `None`:
    /// the sheet could not be run.
    pub fn work_from(mut self, method: &dyn Method, result: Option<&impl Serialize>) -> Self {
        if let Some(r) = result {
            self.work = method.work(&self.input, &Outcome::new(serde_json::to_value(r).unwrap_or_default()));
        }
        self
    }

    /// The sheet's own result tables, taken apart at their headings.
    pub fn own(mut self, build: impl FnOnce(&mut Report)) -> Self {
        self.own = Report::parts(build);
        self
    }

    pub fn schedules(mut self, build: impl FnOnce(&mut Report)) -> Self {
        self.schedules = Report::parts(build);
        self
    }

    pub fn warnings(mut self, w: Vec<String>) -> Self {
        self.warnings = w;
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
            project: self.project.clone(),
            method: self.method_name.clone(),
            method_id: self.method_id.clone(),
            engineer: self.engineer.clone(),
            date: ses_ui::today(),
            sheet: String::new(),
            fingerprint: self.fingerprint.clone(),
            example: self.example,
        }
    }

    /// `slice` of this sheet as the page it prints (ADR 0132). The book is
    /// needed only by a slice that shows theory or sources.
    pub fn page(&self, slice: &Slice, book: Option<&BookView>) -> String {
        self.with_sheet(book, |s| ses_report::slice::page(s, slice))
    }

    /// What a view can leave out of this sheet.
    pub fn parts(&self) -> ses_calc_ui::Parts {
        self.with_sheet(None, |s| {
            let g = ResultGraph::of(s);
            Kind::ALL.into_iter().map(|k| (k, g.parts(k))).filter(|p| !p.1.is_empty()).collect()
        })
    }

    /// The electronic audit of this sheet with its inputs, as a file
    /// (ADR 0148).
    pub fn audit_file(&self, book: Option<&BookView>) -> String {
        let record = self.with_sheet(book, ses_report::audit::record);
        ses_report::audit::file(&record, &self.input, self.example)
    }

    fn with_sheet<T>(&self, book: Option<&BookView>, f: impl FnOnce(&Sheet) -> T) -> T {
        f(&Sheet {
            meta: &self.meta(),
            governing: &self.governing,
            passes: self.passes,
            own: &self.own,
            schedules: &self.schedules,
            options: self.options.as_ref().map(|(own, o)| (own, o.as_slice())),
            schema: self.schema.as_ref(),
            input: &self.input,
            exprs: &self.exprs,
            in_use: &self.in_use,
            views: &self.views,
            work: &self.work,
            warnings: &self.warnings,
            book,
        })
    }
}

/// Steps of the shared `ses_check::Step` shape.
pub fn work_steps(steps: &[ses_check::Step]) -> Vec<WorkStep> {
    steps.iter().map(WorkStep::from).collect()
}
