//! One result graph per sheet, and the slices of it a person reads
//! (ADR 0132; aj, 2026-12-22: "it should just be a matter of presentation
//! of different slices of the graphs").
//!
//! A sheet's result is a graph ([`ResultGraph`]): its verdict, checks, key
//! results, tables, inputs, worked steps, pictures, textbook topics, sources
//! and notes are nodes, and links say what belongs to what (a step *shows* a
//! picture, a topic *explains* a step, a step *cites* a source and *decides*
//! a check). A [`Slice`] says which nodes to show and how much of each; it
//! holds no results. [`page`] draws a slice, on screen and on paper alike.
//!
//! The one-page result, the detailed result and the audit are three slices
//! that ship with SES. An engineer's own view is a fourth, a fifth: the same
//! struct, saved.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_book::BookView;
use ses_calc::Governing;
use ses_calc::schema::{InUse, Kind as InputKind, Schema};
use ses_calc::sketch::View;
use ses_calc::work::{SUMMARY_KEY_ROWS, Work, WorkStep};

use crate::audit;
use crate::doc::{HALF, Meta, Report, label_of, shown_value, load_list_html, table_input_html, worst_each};
use crate::textbook::{Textbook, commentary, sources_html, step_matches};
use crate::svg::{view_html, view_html_for};
use crate::{OptionSheet, esc, math};

/// What a node of the result graph is. In reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Verdict,
    Checks,
    Key,
    /// What gets built or ordered: a bar schedule, the options offered.
    Schedules,
    /// Members ticked for the contractor, beside the sheet's own (ADR 0131).
    Options,
    Inputs,
    Tables,
    Figures,
    Steps,
    Theory,
    Sources,
    Notes,
    /// What a computer checked of the sheet, line by line (ADR 0148).
    Electronic,
}

impl Kind {
    pub const ALL: [Kind; 13] = [
        Kind::Verdict,
        Kind::Checks,
        Kind::Key,
        Kind::Schedules,
        Kind::Options,
        Kind::Inputs,
        Kind::Tables,
        Kind::Figures,
        Kind::Steps,
        Kind::Theory,
        Kind::Sources,
        Kind::Notes,
        Kind::Electronic,
    ];

    /// Stored name.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Verdict => "verdict",
            Kind::Checks => "checks",
            Kind::Key => "key",
            Kind::Schedules => "schedules",
            Kind::Options => "options",
            Kind::Inputs => "inputs",
            Kind::Tables => "tables",
            Kind::Figures => "figures",
            Kind::Steps => "steps",
            Kind::Theory => "theory",
            Kind::Sources => "sources",
            Kind::Notes => "notes",
            Kind::Electronic => "electronic",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Verdict => "Passes or fails",
            Kind::Checks => "Governing checks",
            Kind::Key => "Key results",
            Kind::Schedules => "Schedules",
            Kind::Options => "Options for the contractor",
            Kind::Inputs => "Inputs",
            Kind::Tables => "Result tables",
            Kind::Figures => "Pictures",
            Kind::Steps => "Worked steps",
            Kind::Theory => "Theory and derivations",
            Kind::Sources => "Sources",
            Kind::Notes => "Notes",
            Kind::Electronic => "Electronic audit",
        }
    }
}

/// What to show of a sheet's result graph. Holds no results of its own, so
/// one view works on every sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slice {
    pub name: String,
    pub show: BTreeSet<Kind>,
    /// Steps as answers in a table; otherwise with their equations and
    /// numbers.
    #[serde(default)]
    pub answers_only: bool,
    /// Only the steps that end in a check.
    #[serde(default)]
    pub checks_only: bool,
    /// The first picture only; otherwise each with the step it belongs to.
    #[serde(default)]
    pub one_picture: bool,
    /// The everyday inputs side by side, without the ones under "More".
    #[serde(default)]
    pub short_inputs: bool,
    /// Scaled to print on one page.
    #[serde(default)]
    pub one_page: bool,
    /// Parts left out, by [`Node::part`] ("tables/Bar schedule"). A part a
    /// sheet does not have changes nothing there.
    #[serde(default)]
    pub hide: BTreeSet<String>,
}

impl Slice {
    fn of(name: &str, show: &[Kind]) -> Slice {
        Slice {
            name: name.into(),
            show: show.iter().copied().collect(),
            answers_only: false,
            checks_only: false,
            one_picture: false,
            short_inputs: false,
            one_page: false,
            hide: BTreeSet::new(),
        }
    }

    /// The page that goes in the calc package.
    pub fn one_page() -> Slice {
        Slice {
            one_picture: true,
            short_inputs: true,
            one_page: true,
            ..Slice::of("One page", &[Kind::Verdict, Kind::Checks, Kind::Key, Kind::Schedules, Kind::Options, Kind::Inputs, Kind::Figures])
        }
    }

    /// All the work, for a reviewer who asks for it.
    pub fn detailed() -> Slice {
        Slice::of(
            "Detailed",
            &[
                Kind::Verdict,
                Kind::Checks,
                Kind::Key,
                Kind::Schedules,
                Kind::Options,
                Kind::Inputs,
                Kind::Tables,
                Kind::Figures,
                Kind::Steps,
                Kind::Sources,
                Kind::Notes,
            ],
        )
    }

    /// Everything, with the theory and sources behind each step, for the
    /// engineers who check the calculator itself.
    pub fn audit() -> Slice {
        Slice::of("Audit", &Kind::ALL)
    }

    /// The views every sheet has.
    pub fn built_in() -> [Slice; 3] {
        [Slice::one_page(), Slice::detailed(), Slice::audit()]
    }

    pub fn shows(&self, k: Kind) -> bool {
        self.show.contains(&k)
    }
}

/// Everything a slice is cut from: one run of one sheet.
#[derive(Clone, Copy)]
pub struct Sheet<'a> {
    pub meta: &'a Meta,
    pub governing: &'a [Governing],
    pub passes: Option<bool>,
    /// The sheet's own result tables: title and HTML ([`Report::parts`]).
    pub own: &'a [(String, String)],
    /// What gets built, in the same form. On the one page too.
    pub schedules: &'a [(String, String)],
    /// The sheet's own member, then every other one ticked.
    pub options: Option<(&'a OptionSheet, &'a [OptionSheet])>,
    /// `None`: the sheet has no inputs of its own to list (its values name
    /// their sources instead).
    pub schema: Option<&'a Schema>,
    pub input: &'a Value,
    pub exprs: &'a BTreeMap<String, String>,
    /// The value in use for each input left blank.
    pub in_use: &'a [InUse],
    pub views: &'a [View],
    pub work: &'a Work,
    pub warnings: &'a [String],
    pub book: Option<&'a BookView>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    /// The part a view can leave out: "steps/Bending", "tables/Bar
    /// schedule". Empty: the node goes with its kind.
    pub part: String,
}

/// How two nodes belong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// step → picture it is worked from.
    Shows,
    /// topic → step it explains.
    Explains,
    /// step or topic → source.
    Cites,
    /// step → governing check it ends in.
    Decides,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResultGraph {
    pub nodes: Vec<Node>,
    /// Indices into `nodes`.
    pub links: Vec<(usize, Role, usize)>,
    /// The picture that stands for the whole sheet, when its method names one.
    pub one_picture: Option<usize>,
}

/// The work with every step numbered as it prints, so leaving steps out
/// never renumbers the rest.
fn numbered(work: &Work) -> Work {
    let mut w = work.clone();
    for (k, s) in w.steps.iter_mut().enumerate() {
        s.n = s.number(k);
    }
    w
}

fn figure_key(v: &View) -> String {
    format!("{}\u{1}{}", v.id, v.title)
}

/// Pictures the input groups print already.
fn input_views(schema: Option<&Schema>, value: &Value) -> BTreeSet<String> {
    schema
        .into_iter()
        .flat_map(|s| &s.groups)
        .filter(|g| g.applies(value))
        .filter_map(|g| g.report.clone().or_else(|| g.view.clone()))
        .collect()
}

/// The view that stands for the whole sheet, when its method names one. A
/// criteria sheet has no schema to name it in: its work puts that one first.
fn one_picture<'a>(s: &Sheet<'a>) -> Option<&'a View> {
    let Some(schema) = s.schema else { return s.work.figures.first().map(|f| &f.view) };
    let id = schema.one_picture.as_deref()?;
    s.views.iter().find(|v| v.id == id)
}

/// Whether `v` is a drawing of its own, not one an input group prints. The
/// sheet's one picture is, unless `slice` prints the inputs with pictures.
fn own_view(s: &Sheet, slice: &Slice, used: &BTreeSet<String>, v: &View) -> bool {
    let inputs_draw = slice.shows(Kind::Inputs) && !slice.short_inputs;
    !used.contains(&v.id) || (!inputs_draw && one_picture(s).is_some_and(|o| o.id == v.id))
}

impl ResultGraph {
    /// The result graph of `s`.
    pub fn of(s: &Sheet) -> ResultGraph {
        let mut g = ResultGraph::default();
        g.add(Kind::Verdict, "verdict", "Verdict", "");
        for c in worst_each(s.governing) {
            g.add(Kind::Checks, &c.label, &c.label, "");
        }
        for (k, _) in &s.work.key {
            g.add(Kind::Key, k, k, "");
        }
        for grp in s.schema.into_iter().flat_map(|x| &x.groups).filter(|x| x.applies(s.input)) {
            g.add(Kind::Inputs, &grp.id, &grp.label, &grp.label);
        }
        if s.schema.is_some_and(|x| x.groups.is_empty()) {
            g.add(Kind::Inputs, "all", "Inputs", "");
        }
        for (t, _) in s.schedules {
            g.add(Kind::Schedules, t, t, t);
        }
        for o in s.options.into_iter().flat_map(|o| o.1) {
            g.add(Kind::Options, &o.label, &o.label, "");
        }
        for (t, _) in s.own {
            g.add(Kind::Tables, t, t, t);
        }
        let used = input_views(s.schema, s.input);
        let one = one_picture(s);
        g.one_picture = one.map(|v| g.add(Kind::Figures, &figure_key(v), &v.title, ""));
        for v in s.views.iter().filter(|v| !used.contains(&v.id)) {
            g.add(Kind::Figures, &figure_key(v), &v.title, "");
        }
        let work = numbered(s.work);
        for st in &work.steps {
            let step = g.add(Kind::Steps, &st.n, &st.title, &st.group);
            for v in work.figures_for(&st.n) {
                let fig = g.add(Kind::Figures, &figure_key(v), &v.title, "");
                g.links.push((step, Role::Shows, fig));
            }
            for r in &st.refs {
                let src = g.add(Kind::Sources, r, r, "");
                g.links.push((step, Role::Cites, src));
            }
            if let Some(ratio) = st.check.as_ref().and_then(|c| c.ratio) {
                let ends_in = |c: &Governing| c.ratio.is_finite() && (c.ratio - ratio).abs() <= 1e-9 * ratio.abs().max(1.0);
                for c in worst_each(s.governing).iter().filter(|c| ends_in(c)) {
                    let to = g.add(Kind::Checks, &c.label, &c.label, "");
                    g.links.push((step, Role::Decides, to));
                }
            }
        }
        for t in s.book.into_iter().flat_map(|b| &b.topics) {
            let topic = g.add(Kind::Theory, &t.key, &t.title, "");
            for st in work.steps.iter().filter(|x| step_matches(x, &t.steps)) {
                let step = g.add(Kind::Steps, &st.n, &st.title, &st.group);
                g.links.push((topic, Role::Explains, step));
            }
            for c in t.checks.iter().filter(|c| matches!(c.kind.as_str(), "code" | "book")) {
                let src = g.add(Kind::Sources, &c.label, &c.label, "");
                g.links.push((topic, Role::Cites, src));
            }
        }
        for (k, n) in s.warnings.iter().enumerate() {
            g.add(Kind::Notes, &k.to_string(), n, "");
        }
        g
    }

    /// The node `kind`/`key`, added if it is not there. Its index.
    fn add(&mut self, kind: Kind, key: &str, title: &str, part: &str) -> usize {
        let id = format!("{}/{key}", kind.id());
        if let Some(k) = self.nodes.iter().position(|n| n.id == id) {
            return k;
        }
        let part = if part.is_empty() { String::new() } else { format!("{}/{part}", kind.id()) };
        self.nodes.push(Node { id, kind, title: title.into(), part });
        self.nodes.len() - 1
    }

    /// The parts a view can leave out, in reading order: (part, title).
    pub fn parts(&self, kind: Kind) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for n in self.nodes.iter().filter(|n| n.kind == kind && !n.part.is_empty()) {
            if !out.iter().any(|(p, _)| *p == n.part) {
                out.push((n.part.clone(), n.part.split_once('/').map(|x| x.1).unwrap_or_default().to_string()));
            }
        }
        out
    }

    /// The nodes `slice` shows, by id.
    pub fn select(&self, slice: &Slice, work: &Work) -> BTreeSet<String> {
        let checked: BTreeSet<String> =
            work.steps.iter().enumerate().filter(|(_, s)| s.check.is_some()).map(|(k, s)| format!("steps/{}", s.number(k))).collect();
        let mut on: Vec<bool> = self
            .nodes
            .iter()
            .map(|n| slice.shows(n.kind) && !slice.hide.contains(&n.part) && !(slice.checks_only && n.kind == Kind::Steps && !checked.contains(&n.id)))
            .collect();
        // A picture comes with a step that shows it; one no step shows
        // belongs to the sheet. A source comes with what cites it.
        for (role, kind) in [(Role::Shows, Kind::Figures), (Role::Cites, Kind::Sources)] {
            let whole = match role {
                Role::Shows => !slice.shows(Kind::Steps) || slice.answers_only || slice.one_picture,
                _ => !slice.shows(Kind::Steps) && !slice.shows(Kind::Theory),
            };
            if whole {
                continue;
            }
            for k in 0..self.nodes.len() {
                if self.nodes[k].kind != kind || !on[k] {
                    continue;
                }
                let mut from = self.links.iter().filter(|(_, r, to)| *r == role && *to == k).peekable();
                if from.peek().is_some() && !from.any(|(f, _, _)| on[*f]) {
                    on[k] = false;
                }
            }
        }
        if slice.one_picture {
            // The picture the sheet names, else the first the work uses,
            // else the sheet's first.
            let of_step = self.links.iter().find(|(_, r, _)| *r == Role::Shows).map(|(_, _, f)| *f);
            let first = self.one_picture.or(of_step).or_else(|| self.nodes.iter().position(|n| n.kind == Kind::Figures));
            for (k, n) in self.nodes.iter().enumerate() {
                if n.kind == Kind::Figures {
                    on[k] &= Some(k) == first;
                }
            }
        }
        self.nodes.iter().zip(on).filter(|(_, on)| *on).map(|(n, _)| n.id.clone()).collect()
    }
}

/// Scales a one-page view down until it fits its sheet of paper, no further
/// than type an engineer can still read. A page still too long then sets its
/// inputs closer together and its pictures smaller. Runs on screen and in
/// print.
const FIT: &str = r#"<style>@page{size:letter;margin:.45in .5in}
.one-page{width:7.5in!important;max-width:none!important}
@media print{.one-page{padding:0!important}}
@media screen{.one-page{min-height:10in}}
.one-page .fig svg{max-height:3.1in;width:auto;max-width:100%}
.one-page.lead .fig svg{max-height:4.4in}
.pair{display:grid;grid-template-columns:1fr 1fr;gap:0 14px}
.pair>div{min-width:0}
.one-page th.r{white-space:normal}
.one-page.tight .tb2{grid-template-columns:repeat(3,1fr)}
.one-page.tight .fig{text-align:center}
.one-page.tight .fig svg{max-height:2.5in}
.one-page.tight .fig .cap,.one-page.tight .fig figcaption{display:inline;margin-right:.6em}
.one-page.tight .in3{grid-template-columns:repeat(4,1fr)}
.top2{display:grid;grid-template-columns:2fr 3fr;gap:0 14px}
.one-page h2{margin:9px 0 4px}
.more{break-before:page;max-width:7.5in}
@media print{.more{padding:0!important}}
.code-fig{break-inside:avoid}
.code-fig .fig svg{max-height:2.15in;width:auto;max-width:100%}
.code-fig table{font-size:9.5px;margin:2px 0}
.code-fig h2{margin-top:10px}.code-fig h3{margin:5px 0 2px}.code-fig .fig{margin:3px 0}
.code-fig td,.code-fig th{padding:1.5px 4px}</style><script>(function(){
var p=document.querySelector('.one-page');if(!p)return;
var tall=10*96,wide=7.5*96;
p.style.boxSizing='border-box';p.style.minHeight='0';p.style.padding='0';
var z;function fit(){for(z=1;z>0.6;z-=0.02){p.style.zoom=z;p.style.setProperty('width',(wide/z)+'px','important');if(p.getBoundingClientRect().height<=tall-2)return true;}return false;}
if(!fit()){p.classList.add('tight');fit();}
p.style.padding='';p.style.minHeight='';p.setAttribute('data-zoom',z.toFixed(2));
})();</script>"#;

/// `slice` of the sheet as one HTML document.
pub fn page(s: &Sheet, slice: &Slice) -> String {
    let work = numbered(s.work);
    let graph = ResultGraph::of(s);
    let on = graph.select(slice, &work);
    let has = |kind: Kind, key: &str| on.contains(&format!("{}/{key}", kind.id()));
    let mut r = Report::new(&slice.name, s.meta);
    if slice.one_page {
        // The picture a method names carries the loads, so it gets more room.
        r.page_class(if one_picture(s).is_some() { "one-page lead" } else { "one-page" });
    }

    if !work.basis.is_empty() {
        r.raw(&format!(r#"<p class="basis"><b>Code basis:</b> {}</p>"#, esc(&work.basis.join(" · "))));
    }
    if slice.shows(Kind::Verdict) {
        // Values other sheets read pass or fail nothing.
        if s.passes.is_some() || !s.governing.is_empty() {
            // A missing site value comes before any ratio: they were worked
            // without it. On example values there is no verdict at all.
            let waits = s.passes == Some(false) && !s.meta.example;
            match s.warnings.iter().find(|w| waits && ses_calc::own::says_missing(w)) {
                Some(why) => r.not_complete(why),
                None => r.verdict(s.passes, &failing(s.governing)),
            };
        }
    }
    if slice.one_page || slice.shows(Kind::Electronic) {
        let found = audit::record(s);
        if slice.shows(Kind::Electronic) {
            r.h2("Electronic audit");
            r.raw(&audit::html(&found));
        } else if !work.steps.is_empty() {
            r.raw(&format!(r#"<p class="audited"><span class="{}">{}</span></p>"#, if found.agrees() { "ok" } else { "ng" }, esc(&found.short())));
        }
    }
    // The checks with their numbers take the page's width.
    let full = !work.checks.is_empty();
    // One page: the checks beside the key results.
    let beside = !full && slice.one_page && slice.shows(Kind::Checks) && slice.shows(Kind::Key) && !s.governing.is_empty() && (1..=SUMMARY_KEY_ROWS).contains(&work.key.len());
    if beside {
        r.raw(r#"<div class="top2"><div>"#);
    }
    if slice.shows(Kind::Checks) {
        if full {
            r.checks(&work.checks);
        } else {
            r.ratios(s.governing);
        }
    }
    if beside {
        r.raw("</div><div>");
    }
    let hands = work.passes_on.as_ref().filter(|_| slice.shows(Kind::Key));
    let paired = hands.filter(|t| slice.one_page && t.head.len() <= 4);
    if paired.is_some() {
        r.raw(r#"<div class="pair"><div>"#);
    }
    if slice.shows(Kind::Key) {
        if work.key.len() > SUMMARY_KEY_ROWS {
            r.h2("Key results");
            r.raw(&key_columns(&work.key, if slice.one_page { KEY_MAX } else { usize::MAX }));
        } else {
            r.key_results(&work.key);
        }
    }
    if let Some(t) = hands {
        if paired.is_some() {
            r.raw("</div><div>");
        }
        r.h2(&t.title);
        r.step_table(t);
        if paired.is_some() {
            r.raw("</div></div>");
        }
    }
    if beside {
        r.raw("</div></div>");
    }
    parts(&mut r, s.schedules.iter().filter(|(t, _)| has(Kind::Schedules, t)));
    if let Some((own, options)) = s.options.filter(|_| slice.shows(Kind::Options)) {
        // Each option's numbers, unless its steps follow below.
        if slice.shows(Kind::Tables) && (slice.answers_only || !slice.shows(Kind::Steps)) {
            r.options_report(own, options);
        } else {
            r.options_summary(own, options);
        }
    }
    let kept = Work {
        steps: work.steps.iter().filter(|x| has(Kind::Steps, &x.n)).cloned().collect(),
        figures: if slice.shows(Kind::Figures) && !slice.one_picture { work.figures.clone() } else { Vec::new() },
        ..work.clone()
    };
    // Pictures the steps below print beside themselves: not printed twice.
    let with_steps = slice.shows(Kind::Steps) && !slice.answers_only && !slice.one_picture;
    let beside_steps: BTreeSet<String> = kept
        .figures
        .iter()
        .filter(|f| with_steps && kept.numbers().iter().any(|n| f.steps.contains(n)))
        .map(|f| f.view.id.clone())
        .collect();
    let figures: Vec<&View> = {
        let used = input_views(s.schema, s.input);
        let own = s.views.iter().filter(|v| own_view(s, slice, &used, v) && !beside_steps.contains(&v.id));
        let mut seen = BTreeSet::new();
        // A step's picture prints with its step, when its step prints whole.
        let of_steps = work.figures.iter().map(|f| &f.view).filter(|_| !with_steps);
        own.chain(of_steps).filter(|v| has(Kind::Figures, &figure_key(v)) && seen.insert(figure_key(v))).collect()
    };
    if slice.one_page {
        match work.diagram.as_ref().filter(|_| slice.shows(Kind::Figures)) {
            Some(d) if !figures.is_empty() => {
                r.raw(r#"<div class="pair">"#);
                for v in figures.iter().copied().chain([d]) {
                    r.raw(&view_html_for(v, &HALF));
                }
                r.raw("</div>");
            }
            _ => {
                for v in &figures {
                    r.figure(v);
                }
            }
        }
    }
    if let Some(schema) = s.schema.filter(|_| slice.shows(Kind::Inputs)) {
        let keep = Schema { groups: schema.groups.iter().filter(|g| has(Kind::Inputs, &g.id)).cloned().collect(), ..schema.clone() };
        if slice.short_inputs {
            r.raw(&short_inputs(&keep, s.input));
        } else if schema.groups.is_empty() || !keep.groups.is_empty() {
            r.inputs_beside(&keep, s.input, s.views, s.exprs, s.in_use, with_steps.then_some(&beside_steps));
        }
    }
    parts(&mut r, s.own.iter().filter(|(t, _)| has(Kind::Tables, t)));
    if !slice.one_page && !figures.is_empty() {
        r.h2("Drawings");
        for v in &figures {
            r.figure(v);
        }
    }

    let book = s.book.filter(|_| slice.shows(Kind::Theory));
    let text = Textbook {
        meta: s.meta,
        book,
        schema: None,
        value: s.input,
        views: s.views,
        steps: if slice.answers_only { &[] } else { &kept.steps },
        work: Some(&kept),
        governing: s.governing,
        passes: s.passes,
        warnings: s.warnings,
    };
    if slice.answers_only && !kept.steps.is_empty() {
        r.h2("Results of each step");
        answers(&mut r, &kept.steps);
    }
    if slice.shows(Kind::Theory) {
        r.raw(&format!(r#"<div class="book">{}</div>"#, commentary(&text)));
    } else if !slice.answers_only {
        r.detailed_steps(&kept);
    }
    if let Some((_, options)) = s.options.filter(|_| slice.shows(Kind::Options) && slice.shows(Kind::Steps) && !slice.answers_only) {
        r.options_detailed(options);
    }
    if slice.shows(Kind::Sources) {
        if book.is_some() {
            r.raw(&format!(r#"<div class="book">{}</div>"#, sources_html(&text)));
        }
        let cited: Vec<&Node> = graph
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::Sources && on.contains(&n.id))
            .filter(|n| graph.links.iter().any(|(f, _, to)| graph.nodes[*to].id == n.id && graph.nodes[*f].kind == Kind::Steps))
            .collect();
        if !cited.is_empty() {
            r.h2("Sources of the worked steps");
            let mut h = String::from(r#"<ul class="sources">"#);
            for n in cited {
                let from: Vec<&str> = graph
                    .links
                    .iter()
                    .filter(|(f, role, to)| *role == Role::Cites && graph.nodes[*to].id == n.id && on.contains(&graph.nodes[*f].id))
                    .filter_map(|(f, _, _)| graph.nodes[*f].id.strip_prefix("steps/"))
                    .collect();
                let steps = match from.len() {
                    0 => String::new(),
                    1 => format!(" (step {})", from[0]),
                    _ => format!(" (steps {})", from.join(", ")),
                };
                let _ = write!(h, "<li>{}{}</li>", esc(&n.title), esc(&steps));
            }
            h.push_str("</ul>");
            r.raw(&h);
        }
    }
    if slice.shows(Kind::Notes) {
        r.notes("Notes", s.warnings);
    }
    if slice.one_page {
        r.after(&more_pages(s, &work, slice));
        r.after(FIT);
    } else if slice.shows(Kind::Tables) {
        // The pictures print with the steps that use them.
        for x in work.sections.iter().filter(|x| !x.tables.is_empty()) {
            r.h2(&x.title);
            for t in &x.tables {
                r.h3(&t.title);
                r.step_table(t);
            }
        }
    }
    r.finish()
}

/// The code's figures and tables, on pages after the summary. Each figure
/// stays with its tables; as many go on a page as fit.
fn more_pages(s: &Sheet, work: &Work, slice: &Slice) -> String {
    if work.sections.is_empty() || !slice.shows(Kind::Figures) {
        return String::new();
    }
    let body = Report::fragment(|r| {
        for x in &work.sections {
            r.raw(r#"<section class="code-fig">"#).h2(&x.title);
            if !x.note.is_empty() {
                r.para(&x.note);
            }
            let two = x.views.len() > 1;
            if two {
                r.raw(r#"<div class="pair">"#);
            }
            for v in &x.views {
                r.raw(&if two { view_html_for(v, &HALF) } else { view_html(v) });
            }
            if two {
                r.raw("</div>");
            }
            for t in &x.tables {
                r.h3(&t.title);
                r.step_table(t);
            }
            r.raw("</section>");
        }
    });
    let title = if s.meta.title.is_empty() { &s.meta.method } else { &s.meta.title };
    format!(r#"<div class="page more"><h1>{}</h1><p class="sub">{} — figures and tables of the code</p>{}</div>"#, esc(title), esc(&s.meta.method), body)
}

fn parts<'a>(r: &mut Report, list: impl Iterator<Item = &'a (String, String)>) {
    for (title, html) in list {
        if !title.is_empty() {
            r.h2(title);
        }
        r.raw(html);
    }
}

fn failing(governing: &[Governing]) -> String {
    let bad: Vec<String> = worst_each(governing).into_iter().filter(|g| !g.ok).map(|g| g.label).collect();
    if bad.is_empty() { String::new() } else { format!("not satisfied: {}", bad.join(", ")) }
}

/// Steps as one table: what, the answer, where it comes from.
fn answers(r: &mut Report, steps: &[WorkStep]) {
    let mut h = String::from(r#"<table class="kv"><thead><tr><th>Step</th><th>Answer</th><th>From</th></tr></thead><tbody>"#);
    let mut group = "";
    for s in steps {
        if !s.group.is_empty() && s.group != group {
            group = &s.group;
            let _ = write!(h, r#"<tr class="gov"><td colspan="3">{}</td></tr>"#, esc(group));
        }
        let check = match &s.check {
            Some(c) if c.ok => r#" <span class="ok">OK</span>"#,
            Some(_) => r#" <span class="ng">NG</span>"#,
            None => "",
        };
        let _ = write!(h, "<tr><td>{} {}</td><td>{}{check}</td><td>{}</td></tr>", esc(&s.n), esc(&s.title), math::text_html(&s.result), esc(&s.refs.join("; ")));
    }
    h.push_str("</tbody></table>");
    r.raw(&h);
}

/// The most key results a page takes, in two columns.
const KEY_MAX: usize = 56;

/// Many key results (a building's wind) in two columns. What does not fit
/// is counted, never dropped in silence.
fn key_columns(rows: &[(String, String)], most: usize) -> String {
    let mut h = String::from(r#"<div class="in2">"#);
    for (k, v) in rows.iter().take(most) {
        let _ = write!(h, "<div><span>{}</span><b>{}</b></div>", esc(k), math::text_html(v));
    }
    h.push_str("</div>");
    if rows.len() > most {
        let _ = write!(h, r#"<p class="muted">{} more values are in the detailed results.</p>"#, rows.len() - most);
    }
    h
}

/// The table without the columns that are blank or zero in every row: they
/// say nothing is there, and the detailed view lists them.
fn used_columns(spec: &ses_calc::schema::InputSpec, v: Option<&Value>) -> ses_calc::schema::InputSpec {
    let rows = v.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let mut out = spec.clone();
    if let InputKind::Table { columns, .. } = &mut out.kind {
        columns.retain(|c| rows.iter().any(|r| r.pointer(&c.path).is_some_and(|x| !x.is_null() && x.as_f64() != Some(0.0) && x.as_str() != Some(""))));
    }
    out
}

/// The everyday inputs in columns, each group's tables under them.
fn short_inputs(schema: &Schema, value: &Value) -> String {
    let mut cells = String::new();
    let mut tables = String::new();
    for g in schema.groups.iter().filter(|g| g.applies(value)) {
        for spec in schema.in_group(&g.id).filter(|i| i.applies(value)) {
            let v = value.pointer(&spec.path);
            if matches!(spec.kind, InputKind::Table { .. }) {
                if v.and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
                    let spec = &used_columns(spec, v);
                    let cols = match &spec.kind {
                        InputKind::Table { columns, .. } => columns.len(),
                        _ => 0,
                    };
                    // Up to five columns read at half the page's width.
                    let _ = write!(tables, r#"<div{}>{}</div>"#, if cols > 5 { r#" class="wide""# } else { "" }, table_input_html(spec, v));
                }
                continue;
            }
            let shown = shown_value(spec, v);
            // A blank, a zero or a "no" says nothing is there: not worth a
            // line on one page. The detailed view lists every input.
            let none = matches!(shown.as_str(), "—" | "No") || shown.starts_with("default") || v.and_then(Value::as_f64) == Some(0.0);
            if spec.advanced || none {
                continue;
            }
            let _ = write!(cells, "<div><b>{}</b> {}</div>", esc(&label_of(spec)), esc(&shown));
        }
    }
    for l in &schema.loads {
        let t = load_list_html(l, value);
        if !t.is_empty() {
            let _ = write!(tables, r#"<div class="wide">{t}</div>"#);
        }
    }
    if cells.is_empty() && tables.is_empty() {
        return String::new();
    }
    format!(r#"<h2>Inputs</h2><div class="in3">{cells}</div><div class="tb2">{tables}</div>"#)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_calc::work::{StepCheck, StepFigure};
    use ses_calc::sketch::{Item, Sketch, Stroke};

    fn view(id: &str) -> View {
        View { id: id.into(), title: format!("{id} picture"), sketch: Sketch { items: vec![Item::Line { a: [0.0, 0.0], b: [1.0, 1.0], stroke: Stroke::Hidden }], ..Default::default() } }
    }

    struct Fixture {
        work: Work,
        governing: Vec<Governing>,
        own: Vec<(String, String)>,
        views: Vec<View>,
        warnings: Vec<String>,
    }

    fn fixture() -> Fixture {
        let step = |group: &str, title: &str, sym: &str, r: &str| WorkStep { group: group.into(), refs: vec![r.into()], ..WorkStep::new(title, &format!("{sym} = a*b"), &format!("{sym} = 2*3"), &format!("{sym} = 6")) };
        let mut bend = step("Bending", "Bending stress", "fb", "NDS 3.3");
        bend.check = Some(StepCheck { ok: true, text: "fb <= Fb'".into(), ratio: Some(0.8) });
        Fixture {
            work: Work {
                steps: vec![step("Statics", "Moment", "M", "statics"), bend, step("Shear", "Shear stress", "fv", "NDS 3.4")],
                figures: vec![StepFigure::new(&["1"], view("moment")), StepFigure::new(&["3"], view("shear"))],
                key: vec![("Section".into(), "2x12".into())],
                ..Default::default()
            },
            governing: vec![Governing::ratio("Bending", 0.8), Governing::ratio("Shear", 0.4)],
            own: Report::parts(|r| {
                r.h2("Combinations").table(&["Combo", "M"], &[vec!["D + L".into(), "100".into()]], None);
                r.h2("Bar schedule").para("bars");
            }),
            views: vec![view("elevation")],
            warnings: vec!["Check the soil".into()],
        }
    }

    fn html(f: &Fixture, s: &Slice) -> String {
        page(&sheet(f, &Meta::default(), &BTreeMap::new()), s)
    }

    fn sheet<'a>(f: &'a Fixture, meta: &'a Meta, exprs: &'a BTreeMap<String, String>) -> Sheet<'a> {
        Sheet { meta, governing: &f.governing, passes: Some(true), own: &f.own, schedules: &[], options: None, schema: None, input: &Value::Null, exprs, in_use: &[], views: &f.views, work: &f.work, warnings: &f.warnings, book: None }
    }

    #[test]
    fn the_graph_links_steps_to_pictures_sources_and_the_check_they_decide() {
        let f = fixture();
        let (meta, none) = (Meta::default(), BTreeMap::new());
        let g = ResultGraph::of(&sheet(&f, &meta, &none));
        let has = |from: &str, role: Role, to: &str| {
            g.links.iter().any(|(a, r, b)| *r == role && g.nodes[*a].id == from && g.nodes[*b].id.starts_with(to))
        };
        assert!(has("steps/1", Role::Shows, "figures/moment"));
        assert!(has("steps/2", Role::Cites, "sources/NDS 3.3"));
        assert!(has("steps/2", Role::Decides, "checks/Bending"));
        assert!(!has("steps/2", Role::Decides, "checks/Shear"));
        assert_eq!(g.parts(Kind::Steps).len(), 3);
    }

    #[test]
    fn a_missing_site_value_heads_the_print() {
        let mut f = fixture();
        f.warnings.insert(0, ses_calc::own::missing("SDS", "the earthquake is not in these checks"));
        let (meta, none) = (Meta::default(), BTreeMap::new());
        let failed = Sheet { passes: Some(false), ..sheet(&f, &meta, &none) };
        let one = page(&failed, &Slice::one_page());
        assert!(one.contains("NO PASS: SDS is missing") && !one.contains("FAILS"));
        let example = Meta { example: true, ..Meta::default() };
        let one = page(&Sheet { meta: &example, ..failed }, &Slice::one_page());
        assert!(one.contains("NO VERDICT, EXAMPLE VALUES") && !one.contains("NO PASS"));
    }

    /// Six input tables of a roof share the page only while each keeps to
    /// its half: a five-column one does, a six-column one takes the width.
    #[test]
    fn a_table_of_five_columns_keeps_to_half_the_page() {
        use ses_calc::schema::{Group, InputSpec};
        let wide = |n: usize| {
            let row: serde_json::Map<String, Value> = (0..n).map(|k| (format!("c{k}"), Value::from(k + 1))).collect();
            let columns = (0..n).map(|k| InputSpec::new(&format!("/c{k}"), &format!("C{k}"), "", InputKind::number(ses_calc::units::Dim::Ratio, ""))).collect();
            let table = InputSpec::new("/rows", "Rows", "g", InputKind::Table { columns, blank: Value::Null });
            let schema = Schema { groups: vec![Group::new("g", "G")], inputs: vec![table], ..Default::default() };
            short_inputs(&schema, &serde_json::json!({ "rows": [row] })).contains(r#"class="wide""#)
        };
        assert!(!wide(5) && wide(6));
    }

    #[test]
    fn one_page_answers_and_detailed_shows_all_the_work() {
        let f = fixture();
        let one = html(&f, &Slice::one_page());
        assert!(one.contains("one-page") && one.contains("2x12") && one.contains("moment picture"));
        assert!(!one.contains("shear picture") && !one.contains("Shear stress") && !one.contains("Combinations"));
        let all = html(&f, &Slice::detailed());
        for part in ["Combinations", "Bar schedule", "Moment", "Shear stress", "moment picture", "shear picture", "elevation picture", "Sources of the worked steps", "Check the soil"] {
            assert!(all.contains(part), "{part} is missing");
        }
        assert!(!all.contains("Audit of the calculator"));
        assert!(html(&f, &Slice::audit()).contains("Audit of the calculator"));
    }

    /// The picture a method names leads the one page even though the loads
    /// group prints it with its inputs, and no view prints it twice.
    #[test]
    fn the_picture_a_method_names_stands_for_the_sheet() {
        let mut f = fixture();
        f.views.push(view("load"));
        let schema = Schema {
            groups: vec![ses_calc::schema::Group::new("loads", "Loads").view("load").report("elevation")],
            one_picture: Some("elevation".into()),
            ..Default::default()
        };
        let (meta, none) = (Meta::default(), BTreeMap::new());
        let html = |s: &Slice| page(&Sheet { schema: Some(&schema), ..sheet(&f, &meta, &none) }, s);
        let one = html(&Slice::one_page());
        assert!(one.contains("elevation picture") && !one.contains("moment picture"));
        let count = |h: &str| h.matches("elevation picture").count();
        assert_eq!(count(&html(&Slice::detailed())), count(&one));
    }

    #[test]
    fn a_part_left_out_takes_its_picture_and_source_and_renumbers_nothing() {
        let f = fixture();
        let mut s = Slice::detailed();
        s.hide.insert("steps/Statics".into());
        s.hide.insert("tables/Bar schedule".into());
        let h = html(&f, &s);
        assert!(!h.contains("moment picture") && !h.contains("Bar schedule"));
        assert!(!h.contains("statics (step"));
        assert!(h.contains("shear picture") && h.contains(r#"<span class="num">3</span>Shear stress"#), "{h}");
    }

    #[test]
    fn steps_can_be_answers_or_only_the_checks() {
        let f = fixture();
        let h = html(&f, &Slice { answers_only: true, ..Slice::detailed() });
        assert!(h.contains("Results of each step") && !h.contains(r#"class="step""#));
        let h = html(&f, &Slice { checks_only: true, ..Slice::detailed() });
        assert!(h.contains("Bending stress") && !h.contains("Shear stress") && !h.contains("shear picture"));
    }

    #[test]
    fn every_ticked_option_is_in_every_view_that_ships() {
        let f = fixture();
        let (meta, exprs) = (Meta::default(), BTreeMap::new());
        let own = OptionSheet { label: "(3) 2x10".into(), passes: true, ..Default::default() };
        let step = WorkStep { title: "Bending of the LVL".into(), ..Default::default() };
        let lvl = OptionSheet { label: "LVL".into(), passes: true, work: Work { steps: vec![step], ..Default::default() }, ..Default::default() };
        let all = [lvl];
        let s = Sheet { options: Some((&own, &all)), ..sheet(&f, &meta, &exprs) };
        for v in Slice::built_in() {
            assert!(page(&s, &v).contains("or LVL"), "{}", v.name);
        }
        assert!(!page(&s, &Slice::one_page()).contains("Bending of the LVL"));
        assert!(page(&s, &Slice::detailed()).contains("Bending of the LVL"));
        let mut without = Slice::detailed();
        without.show.remove(&Kind::Options);
        assert!(!page(&s, &without).contains("LVL"));
    }
}
