//! What `/api/programs` says and hears.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ses_calc::page::Page;
use ses_ports::NodeRef;

use crate::{Problem, Program};

/// A program as it is being changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgramDto {
    pub id: NodeRef,
    pub program: Program,
    /// Say it back when saving (`?version=N`).
    pub revision: u64,
    /// How many versions were kept. Sheets are made with the last one.
    pub kept: u32,
    /// What a sheet made with it names (`NewNode::method`); `None` until a
    /// version is kept.
    pub method: Option<String>,
    /// It was changed after the last version was kept.
    pub changed: bool,
    pub problems: Vec<Problem>,
    pub by: NodeRef,
    pub changed_at: i64,
    pub can_change: bool,
}

/// A line of the list of programs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgramRow {
    pub id: NodeRef,
    pub name: String,
    pub about: String,
    pub kept: u32,
    pub by: NodeRef,
    pub changed_at: i64,
}

/// A kept version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionDto {
    pub number: u32,
    pub program: Program,
    /// What changed, in the words of whoever kept it.
    pub note: String,
    pub by: NodeRef,
    pub kept_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Keep {
    #[serde(default)]
    pub note: String,
}

/// Run a program without saving anything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Try {
    pub program: Program,
    /// Values by name; an input that is not here has its starting value.
    #[serde(default)]
    pub inputs: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tried {
    pub problems: Vec<Problem>,
    /// The page with its numbers in, when it could be worked out.
    pub page: Option<Page>,
    /// Why it could not, when nothing in `problems` says so.
    pub failed: Option<String>,
}
