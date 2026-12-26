//! Sheets people build (ADR 0232, plan "SES visual programming").
//!
//! A **program** is a calculation written as data: the inputs an engineer
//! types, and steps that each work out one value with one formula. The node
//! canvas, the blocks inside a node and the printed sheet will all be views
//! of this one record; none of them keeps its own copy.
//!
//! * [`Program`] is the record, and [`Program::problems`] says what is wrong
//!   with it in words, each beside the thing it is about.
//! * [`Program::page`] makes it a `ses_calc` page, the same bigraph the
//!   shipped calculators describe, and the page engine runs it.
//! * [`ProgramMethod`] is a program as a calculator, so a sheet made with it
//!   is saved, goes stale, is upgraded, prints and keeps its history through
//!   the code every other sheet uses.
//! * The server (feature `server`) keeps the program people are changing and
//!   every version they kept. A kept version never changes: sheets name it.

mod check;
pub mod dto;
mod method;
mod program;
#[cfg(feature = "server")]
mod server;

pub use check::{Level, Problem};
pub use method::{ID_PREFIX, ProgramMethod};
pub use program::{Cited, Formula, Group, InputDef, MAX_THINGS, Program, Role, Step};
#[cfg(feature = "server")]
pub use server::{ProgramStore, register_documents, router};

use ses_ports::{SpaceDecl, spaces};

/// The graph spaces this crate writes. The composition root declares them.
pub const SPACES: &[SpaceDecl] = &[spaces::PROGRAM, spaces::PROGRAM_VERSION];

/// Edge kinds.
pub mod kinds {
    /// program (role `program`) - who made it (role `person`).
    pub const BY: &str = "program.by";
    /// program (role `program`) - who last saved it (role `person`).
    pub const LAST: &str = "program.last";
    /// kept version (role `version`) - its program (role `program`), attr
    /// `number` (1 first).
    pub const VERSION_OF: &str = "program.version_of";
    /// kept version (role `version`) - who kept it (role `person`).
    pub const KEPT_BY: &str = "program.kept_by";
    /// kept version (role `version`) - a code provision a step cites (role
    /// `provision`), attr `step`.
    pub const CITES: &str = "program.cites";
}

/// Document keys (see `ses_ui::use_doc` and the change feed).
pub mod keys {
    use std::fmt::Display;

    /// One program, as it is being changed.
    pub fn program(id: impl Display) -> String {
        format!("program/{id}")
    }
}

#[cfg(test)]
mod tests;
