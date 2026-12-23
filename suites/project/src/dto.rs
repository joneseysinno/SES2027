//! Wire types for the project suite. The server and the desktop UI share them.

use serde::{Deserialize, Serialize};
use ses_ports::NodeRef;
pub use ses_ports::WorkTag;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum ProjectStatus {
    #[n(0)]
    Active,
    #[n(1)]
    Closed,
}

impl ProjectStatus {
    pub fn label(self) -> &'static str {
        match self {
            ProjectStatus::Active => "Active",
            ProjectStatus::Closed => "Closed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum TaskStatus {
    #[n(0)]
    Open,
    #[n(1)]
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(rename_all = "snake_case")]
#[cbor(index_only)]
pub enum TimeStatus {
    #[n(0)]
    Draft,
    #[n(1)]
    Submitted,
    #[n(2)]
    Approved,
    #[n(3)]
    Rejected,
}

impl TimeStatus {
    pub fn label(self) -> &'static str {
        match self {
            TimeStatus::Draft => "Draft",
            TimeStatus::Submitted => "Submitted",
            TimeStatus::Approved => "Approved",
            TimeStatus::Rejected => "Rejected",
        }
    }
}

pub use crate::contacts::{
    ContactField, ContactFields, ContactRole, DuplicatePolicy, ImportContacts, ImportReport,
    ImportRow, MatchReason, RowOutcome,
};

/// A contact (client, vendor, consultant). Projects name one as their client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientDto {
    pub id: NodeRef,
    #[serde(flatten)]
    pub info: ContactFields,
    /// Projects that name this contact as their client.
    #[serde(default)]
    pub projects: usize,
    /// How many times the contact has been saved (graph version). Send it
    /// back as `?version=` so a save on top of someone else's is refused.
    #[serde(default)]
    pub version: u64,
}

impl ClientDto {
    /// `Heritage Homes (Jim Smith)` when there is a contact person who is not
    /// the business itself.
    pub fn display_name(&self) -> String {
        let person = self.info.contact_person.trim();
        if person.is_empty() || person.eq_ignore_ascii_case(self.info.name.trim()) {
            self.info.name.clone()
        } else {
            format!("{} ({person})", self.info.name)
        }
    }
}

/// Create or replace a contact. Old clients sent only `name`, `email` and
/// `notes`; that body still works.
pub type NewClient = ContactFields;

/// The next free project code for a client code (`WCS` -> `WCS251`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextCode {
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDto {
    pub id: NodeRef,
    pub code: String,
    pub name: String,
    pub description: String,
    pub status: ProjectStatus,
    pub client: NodeRef,
    pub client_name: String,
    #[serde(default)]
    pub site: ProjectSite,
}

/// Where and what the job is: the Project Master columns after the client.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, minicbor::Encode, minicbor::Decode)]
#[serde(default)]
pub struct ProjectSite {
    /// Project type: house, basement, ICF, lift plan, letter ...
    #[n(0)]
    pub category: String,
    #[n(1)]
    pub address: String,
    #[n(2)]
    pub city: String,
    #[n(3)]
    pub state: String,
}

impl ProjectSite {
    /// `4717 W 4600 S, Wellsville, UT`, skipping blanks.
    pub fn one_line(&self) -> String {
        [&self.address, &self.city, &self.state]
            .into_iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Project types already used in Project Master, offered as suggestions.
pub const PROJECT_CATEGORIES: &[&str] = &[
    "house",
    "addition",
    "basement",
    "garage",
    "shop/garage",
    "deck",
    "ICF",
    "retaining wall",
    "truss",
    "lift plan",
    "letter",
    "commercial",
    "misc",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewProject {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub client: NodeRef,
    #[serde(default)]
    pub site: ProjectSite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetProjectStatus {
    pub status: ProjectStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberDto {
    pub person: NodeRef,
    pub manager: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMember {
    pub person: NodeRef,
    #[serde(default)]
    pub manager: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskDto {
    pub id: NodeRef,
    pub project: NodeRef,
    pub name: String,
    pub description: String,
    pub status: TaskStatus,
    pub assignee: Option<NodeRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewTask {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub assignee: Option<NodeRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssignTask {
    pub assignee: Option<NodeRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTaskStatus {
    pub status: TaskStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDetail {
    pub project: ProjectDto,
    pub members: Vec<MemberDto>,
    pub tasks: Vec<TaskDto>,
    /// The caller may change membership, close the project, and approve time.
    pub can_manage: bool,
    /// The caller may add tasks and log time.
    pub can_work: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeEntryDto {
    pub id: NodeRef,
    pub project: NodeRef,
    pub project_code: String,
    pub project_name: String,
    pub task: NodeRef,
    pub task_name: String,
    pub person: NodeRef,
    /// Work date, `YYYY-MM-DD`.
    pub date: String,
    pub minutes: u32,
    pub note: String,
    pub billable: bool,
    pub status: TimeStatus,
    pub reject_reason: Option<String>,
    /// True once an invoice line bills this entry; it can no longer change.
    pub billed: bool,
    /// The step inside the task and the rate that bills it.
    #[serde(flatten, default)]
    pub tag: WorkTag,
    /// Breaks counted in `minutes`.
    #[serde(default)]
    pub breaks: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewTimeEntry {
    pub task: NodeRef,
    pub date: String,
    pub minutes: u32,
    #[serde(default)]
    pub note: String,
    #[serde(default = "yes")]
    pub billable: bool,
    #[serde(flatten, default)]
    pub tag: WorkTag,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateTimeEntry {
    pub date: String,
    pub minutes: u32,
    #[serde(default)]
    pub note: String,
    #[serde(default = "yes")]
    pub billable: bool,
    /// A new rate for the entry; absent keeps the one it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_class: Option<String>,
    /// Why it changed; kept with the new figure in the entry's history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RejectTime {
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityDto {
    pub id: NodeRef,
    pub actor: NodeRef,
    pub summary: String,
    /// Milliseconds since the Unix epoch.
    pub at: i64,
}

/// `90` -> `1h 30m`.
pub fn format_minutes(minutes: u32) -> String {
    let (h, m) = (minutes / 60, minutes % 60);
    match (h, m) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_minutes() {
        assert_eq!(format_minutes(0), "0m");
        assert_eq!(format_minutes(45), "45m");
        assert_eq!(format_minutes(120), "2h");
        assert_eq!(format_minutes(90), "1h 30m");
    }
}
