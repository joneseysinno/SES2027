//! Calculations on the graph.
//!
//! A *calc node* is one saved calculation: which method, at which version,
//! with which literal inputs, and the outcome the server computed. What it
//! was fed by other nodes (today: the project's design criteria) is an
//! edge, `calc.input`, stamped with the version of the source it read. So
//! the graph itself can answer "what used this?" and "is this still
//! current?" without any suite knowing the method's types.
//!
//! This crate is not a suite. Suites (analysis today, others tomorrow)
//! group and show calc nodes; they do not own them. Methods come from a
//! [`ses_calc::Registry`] the composition root builds (`ses_calcs::registry`),
//! and port values come from [`PortSource`]s that the owning suites provide.
//!
//! Storage keeps the names calc nodes had when they were "analysis runs"
//! (space 9 `analysis_run`, edge kinds `analysis.about` and
//! `analysis.history`), so existing data loads unchanged.

pub mod dto;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
mod routes;
#[cfg(feature = "server")]
mod store;
#[cfg(feature = "server")]
pub mod view;

#[cfg(feature = "server")]
pub use routes::router;

/// A calc, its alternates, its sizing tries and a project's member-sheet rule
/// are each a document (ADR 0120), at the node's version.
pub fn register_documents(docs: &ses_ports::Documents) {
    use ses_ports::spaces;
    use ses_ports::{Doc, GraphExt, Scope};
    // A calc is heard by those who may read its project (`calc.about`).
    docs.register(spaces::ANALYSIS_RUN, |g, calc, _| {
        Ok(match g.follow(calc, kinds::ABOUT, "project")? {
            Some(project) => vec![Doc::project(project, keys::node(calc), g.version(calc)?)],
            None => Vec::new(),
        })
    });
    // Alternates and tries belong to their calc, and so to its project.
    fn of_calc(
        kind: &'static str,
        key: fn(&ses_ports::NodeRef) -> String,
    ) -> impl Fn(&dyn ses_ports::Graph, &ses_ports::NodeRef, u64) -> ses_ports::GraphResult<Vec<Doc>> {
        move |g, node, _| {
            let Some(calc) = g.follow(node, kind, "calc")? else {
                return Ok(Vec::new());
            };
            let Some(project) = g.follow(&calc, kinds::ABOUT, "project")? else {
                return Ok(Vec::new());
            };
            Ok(vec![Doc::project(project, key(&calc), g.version(node)?)])
        }
    }
    // A project's values are one document: whichever of them moved, screens
    // offering them read the list again.
    docs.register(spaces::CRITERIA_VALUE, |g, value, at_ms| {
        Ok(match ses_codes::owner_of(g, value)? {
            Some(project) => vec![Doc::project(project, keys::values(project), at_ms)],
            None => Vec::new(),
        })
    });
    docs.register(spaces::CALC_VALUE, |g, value, at_ms| {
        let Some(calc) = ses_codes::owner_of(g, value)? else { return Ok(Vec::new()) };
        Ok(match g.follow(&calc, kinds::ABOUT, "project")? {
            Some(project) => vec![Doc::project(project, keys::values(project), at_ms)],
            None => Vec::new(),
        })
    });
    docs.register(spaces::CALC_OFFER, of_calc(kinds::OFFER_OF, |c| keys::alternates(c)));
    docs.register(spaces::CALC_TRIES, of_calc(kinds::TRIES_OF, |c| keys::tries(c)));
    docs.register_owned(spaces::SHEET_RULE, kinds::RULE_OF, "project", Scope::Project, |n| keys::sheet_rule(n));
}
#[cfg(feature = "server")]
pub use store::{
    CalcStore, PortSource, ProjectEntry, Resolved, SheetReader, check_project_access, converters, default_rule, dependents,
    rule_node, used_as_input,
};

pub use ses_calc::{Governing, MethodInfo, MethodVersion, PortKind};

use ses_ports::{SpaceDecl, spaces};

/// The graph spaces this crate writes. The composition root declares them.
pub const SPACES: &[SpaceDecl] = &[
    spaces::ANALYSIS_RUN,
    spaces::ANALYSIS_REVISION,
    spaces::SHEET_RULE,
    spaces::CALC_OFFER,
    spaces::CALC_OPTION,
    spaces::CALC_TRIES,
    spaces::SIZE_FAMILY,
    spaces::CALC_VALUE,
];

/// Document keys (see `ses_ui::use_doc` and the change feed).
pub mod keys {
    use std::fmt::Display;

    /// One calc node, as screens open it and as saves announce it.
    pub fn node(id: impl Display) -> String {
        format!("calc/node/{id}")
    }

    /// Every value the sheets of a project may use.
    pub fn values(project: impl Display) -> String {
        format!("calc/values/{project}")
    }

    /// The alternates a sheet offers (ADR 0079).
    pub fn alternates(id: impl Display) -> String {
        format!("calc/alternates/{id}")
    }

    /// The families a sheet's sizing table tries (ADR 0080).
    pub fn tries(id: impl Display) -> String {
        format!("calc/tries/{id}")
    }

    /// A project's schedules (sheets that name a choice, with alternates).
    pub fn schedule(project: impl Display) -> String {
        format!("calc/schedule/{project}")
    }

    /// A project's rule for sharing sheets among alike members.
    pub fn sheet_rule(project: impl Display) -> String {
        format!("calc/sheet-rule/{project}")
    }
}

/// Edge kinds. The first two keep their pre-refactor spelling so stored
/// data needs no migration.
pub mod kinds {
    /// calc (role `run`) - project (role `project`). Which project a calc belongs to.
    pub const ABOUT: &str = "analysis.about";
    /// calc (role `run`) - snapshot (role `revision`). A prior save.
    pub const HISTORY: &str = "analysis.history";
    /// calc (role `consumer`) - any node (role `source`). The calc read
    /// `source` through port `port` (attr) at graph version
    /// `source_version` (attr).
    pub const INPUT: &str = "calc.input";
    /// Legacy form of [`INPUT`] for the criteria port: run (role `run`) -
    /// criteria (role `criteria`). Read, never written.
    pub const LEGACY_USED: &str = "analysis.used";
    /// calc (role `consumer`) - shared value node (role `source`), attr
    /// `field` (a JSON pointer the method declares in `Method::links`).
    /// The engineer's choice: "this input *is* that value". Evaluation
    /// copies the value in (unit-converted) and records a `calc.input`
    /// binding `field:<path>` at the value's version, so a change to that
    /// one value, and nothing else, marks the calc stale.
    pub const LINK: &str = "calc.link";
    /// calc (role `check`) - thing (role `thing`), attr `role`: the calc
    /// checks that thing, as that role (system-core step 7).
    pub const CHECK_OF: &str = "check.of";
    /// calc (role `check`) - thing (role `thing`), attrs `field` (a JSON
    /// pointer), `reading` (`ses_system::Reading` id) and `unit`: that
    /// input is read from the thing. What was read, at which versions, is
    /// `calc.input` bindings `geo:<field>#<n>`.
    pub const READS: &str = "check.reads";
    /// sheet rule (role `rule`) - project (role `project`): the project's
    /// rule for sharing a sheet among alike members (ADR 0049).
    pub const RULE_OF: &str = "rule.of";
    /// offer (role `offer`) - calc (role `calc`): the sheet whose
    /// alternates the offer lists (ADR 0079).
    pub const OFFER_OF: &str = "offer.of";
    /// offer (role `offer`) - option (role `option`), attr `rank` (0
    /// first): the sheet offers that choice too.
    pub const OFFER_IS: &str = "offer.is";
    /// tries (role `tries`) - calc (role `calc`): the sheet whose sizing
    /// table the tries node lists (ADR 0080).
    pub const TRIES_OF: &str = "tries.of";
    /// tries (role `tries`) - family (role `family`), attr `rank` (0
    /// first): the sizing table tries that family.
    pub const SIZE_TRIES: &str = "size.tries";
    /// Page links (ADR 0100), never stored: drawn in the node editor
    /// inside a calc. value (role `value`) - compute node (role `compute`).
    pub const PAGE_FEEDS: &str = "page.feeds";
    /// compute node (role `compute`) - value (role `value`).
    pub const PAGE_MAKES: &str = "page.makes";
    /// compute node (role `compute`) - code provision (role `provision`).
    pub const PAGE_CITES: &str = "page.cites";
    /// compute node (role `compute`) - library equation (role `provision`):
    /// the node is that equation, and is checked against it.
    pub const PAGE_IS: &str = "page.is";
    /// compute (role `compute`) → a code table key it looks up by (role
    /// `key`): species, grade. Opens into the material (ADR 0106).
    pub const PAGE_KEYS: &str = "page.keys";
}

/// Inputs larger than this are refused: calc inputs are a small set of
/// named values, not documents.
pub const MAX_INPUT_BYTES: usize = 16 * 1024;

/// Saves closer together than this are one editing session: history keeps
/// one row for the session instead of one per auto-save.
pub const SESSION_GAP_MS: i64 = 10 * 60 * 1000;

#[cfg(all(test, feature = "server"))]
mod tests;
