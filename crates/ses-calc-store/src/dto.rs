//! Wire types for `/api/calc`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_calc::{Governing, MethodVersion};
use ses_ports::NodeRef;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewNode {
    /// A method id from `GET /api/calc/methods`.
    pub method: String,
    /// A short label, such as "Pad A, 3rd pick". Blank uses the method name.
    #[serde(default)]
    pub title: String,
    /// When omitted, the method's blank inputs.
    #[serde(default)]
    pub input: Option<Value>,
    /// Which inputs read shared values. When omitted, every input the
    /// method declares linkable is linked to the project's value of the
    /// same concept, where there is exactly one.
    #[serde(default)]
    pub links: Option<Vec<LinkChoice>>,
    /// Expressions kept with `input`, by input path.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exprs: std::collections::BTreeMap<String, String>,
    /// A copy of this calc: its links to project values are kept, so the
    /// copy follows the project as the original does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<NodeRef>,
}

/// What bringing a project's sheets up to date did.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct RefreshDto {
    /// The sheets run again, each after the sheets it reads.
    pub updated: Vec<NodeRef>,
    /// Sheets that passed before and do not now.
    pub now_fail: Vec<NodeRef>,
    /// Sheets left as they were, with why. They stay marked stale.
    pub failed: Vec<(NodeRef, String)>,
}

/// An input read from a thing (system-core step 7): `field` (a JSON
/// pointer in the method's input) gets `reading` of `thing` (an
/// `ses_system::Reading` id such as `span`), in `unit` ("ft", "in").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ThingInput {
    pub field: String,
    pub thing: NodeRef,
    pub reading: String,
    pub unit: String,
    /// When several things feed `field` (a sheet that covers a group),
    /// the smallest is the worst instead of the biggest (ADR 0049).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub low: bool,
}

/// A thing a check is of, and the role it plays for it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CheckOf {
    pub thing: NodeRef,
    #[serde(default)]
    pub role: String,
}

/// A check slot (system-core step 6): `thing` plays `role`, which
/// `method` checks. `check` is the check that fills it, if one was run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SlotDto {
    pub thing: NodeRef,
    pub role: String,
    pub method: String,
    pub check: Option<NodeRef>,
    /// The check's inputs moved since it ran (false when there is none).
    pub stale: bool,
}

/// One run of a project's checks along its flows (system-core step 8).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct FlowRunDto {
    /// The checks re-run, wave by wave. A wave's checks ran together.
    pub waves: Vec<Vec<NodeRef>>,
    /// Things on a flow loop: their checks were not run.
    pub loops: Vec<NodeRef>,
    /// Checks that could not run, with why.
    pub failed: Vec<(NodeRef, String)>,
}

/// A new check of things.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NewCheck {
    pub method: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub input: Option<Value>,
    pub of: Vec<CheckOf>,
    #[serde(default)]
    pub reads: Vec<ThingInput>,
}

/// Link one input to a shared value (`value: None` unlinks it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkChoice {
    /// The input's JSON pointer, as `Method::links` declares it.
    pub field: String,
    #[serde(default)]
    pub value: Option<NodeRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetLinks {
    pub links: Vec<LinkChoice>,
}

/// One linkable input of a calc, and what it is linked to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkDto {
    pub field: String,
    pub label: String,
    /// The quantity concept the input expects (`concrete.fc`).
    pub concept: String,
    /// The unit the method reads it in.
    pub unit: String,
    /// The linked value node, if linked.
    #[serde(default)]
    pub value: Option<NodeRef>,
    #[serde(default)]
    pub value_label: Option<String>,
    /// The linked value now, in `unit`.
    #[serde(default)]
    pub value_now: Option<f64>,
    /// The linked value moved since the calc last read it.
    #[serde(default)]
    pub stale: bool,
    /// Not linked, and still at the number the sheet started with: it takes
    /// the project's value once there is one (ADR 0170).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveNode {
    #[serde(default)]
    pub title: String,
    pub input: Value,
    /// Expressions typed into number inputs, by input path. The server
    /// works them out into `input` before running (`ses_calc::exprs`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exprs: ses_calc::exprs::Exprs,
}

/// One port as this calc last read it, and whether that is still current.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BindingDto {
    pub port: String,
    /// The node the value came from; `None` when nothing was linked and the
    /// method used the port's default.
    pub source: Option<NodeRef>,
    /// The source's graph version when the calc read it.
    #[serde(default)]
    pub source_version: Option<u64>,
    /// The revision number the source shows people (criteria "rev 4").
    #[serde(default)]
    pub revision: u32,
    /// The source has changed (or been replaced) since this calc read it.
    #[serde(default)]
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalcNodeDto {
    pub id: NodeRef,
    pub project: NodeRef,
    pub method: String,
    pub method_name: String,
    /// The method version that produced `result`. Pinned: a newer
    /// *major* version never silently recomputes it (see `needs_upgrade`).
    pub method_version: MethodVersion,
    /// What this server runs today.
    pub current_version: MethodVersion,
    /// The stored major is behind the server's: saves are refused until
    /// the calc is upgraded (preview first).
    #[serde(default)]
    pub needs_upgrade: bool,
    pub title: String,
    pub input: Value,
    /// Expressions typed into number inputs, by input path.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exprs: ses_calc::exprs::Exprs,
    /// What the server computed. Always the server's number.
    pub result: Value,
    #[serde(default)]
    pub governing: Vec<Governing>,
    #[serde(default)]
    pub passes: Option<bool>,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// sha256 of (method, version, inputs, bound values). Equal
    /// fingerprints mean the same calculation.
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub bindings: Vec<BindingDto>,
    /// Inputs the method lets you link to shared values (criteria f′c,
    /// a surface's snow load...), and their links.
    #[serde(default)]
    pub links: Vec<LinkDto>,
    /// Any binding is stale: the result may no longer match its inputs.
    #[serde(default)]
    pub stale: bool,
    pub author: NodeRef,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    /// When the calc was issued. Issued calcs are frozen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issued_at: Option<i64>,
    /// The inputs are the member's own, not the example a new sheet opens
    /// with (ADR 0166).
    #[serde(default)]
    pub own: bool,
    /// Graph version of the node; send back as `?version=` on save.
    #[serde(default)]
    pub revision: u64,
}

impl CalcNodeDto {
    /// The criteria revision this calc read, if it read one.
    pub fn criteria_revision(&self) -> u32 {
        self.bindings
            .iter()
            .find(|b| b.port == "criteria")
            .map(|b| b.revision)
            .unwrap_or(0)
    }
}

/// One prior save of a calc.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntryDto {
    pub id: NodeRef,
    pub title: String,
    pub saved_at: i64,
    pub input: Value,
    #[serde(default)]
    pub method_version: Option<MethodVersion>,
}

/// What upgrading a calc to the current method version would change.
/// Nothing is saved until the upgrade is accepted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpgradePreviewDto {
    pub id: NodeRef,
    pub from: MethodVersion,
    pub to: MethodVersion,
    /// Inputs after the method's migration steps.
    pub input: Value,
    pub before: Vec<Governing>,
    pub after: Vec<Governing>,
    #[serde(default)]
    pub passes_before: Option<bool>,
    #[serde(default)]
    pub passes_after: Option<bool>,
    pub result: Value,
    /// The stored result differs from what the current version computes.
    pub result_changes: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueBody {
    /// `true` freezes the calc; `false` reopens it (admins only).
    pub issued: bool,
}

/// A calc that read a node, directly or through other calcs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DependentDto {
    pub id: NodeRef,
    pub project: NodeRef,
    pub method: String,
    pub title: String,
    /// 1 = reads the node directly, 2 = reads a calc that does, ...
    pub depth: u32,
    pub stale: bool,
}

// --- Member sheets (ADR 0049) ---------------------------------------------

/// One input's own tolerance.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct InputToleranceDto {
    /// The input pointer (`/span_ft`).
    pub input: String,
    pub percent: f64,
    #[serde(default)]
    pub absolute: f64,
}

/// A project's rule for sharing one sheet among alike members.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SheetRuleDto {
    /// Allowance under the worst number, in percent of it.
    pub percent: f64,
    /// Allowance in the input's own unit; the bigger allowance applies.
    #[serde(default)]
    pub absolute: f64,
    /// Inputs with their own tolerance.
    #[serde(default)]
    pub inputs: Vec<InputToleranceDto>,
    /// Properties that need not match.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// At most this many members on one sheet; 0 is no limit.
    #[serde(default)]
    pub most: u32,
}

/// One number a member feeds its sheet.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MemberNumberDto {
    pub input: String,
    pub value: f64,
    /// The unit the input is in (`ft`, `in`, `lb`, empty for a count).
    pub unit: String,
    /// A smaller number is harder on the check.
    #[serde(default)]
    pub low: bool,
    /// Nothing upstream is checked yet, so this number is not known.
    #[serde(default)]
    pub lost: bool,
}

/// A member a sheet covers.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CoveredDto {
    pub thing: NodeRef,
    pub name: String,
    pub kind: String,
    pub role: String,
    pub numbers: Vec<MemberNumberDto>,
    /// The inputs whose worst number is this member's.
    pub governs: Vec<String>,
}

/// The worst number of one input over a sheet's members.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct EnvelopeDto {
    pub input: String,
    pub value: f64,
    pub unit: String,
    #[serde(default)]
    pub low: bool,
    /// The member it came from.
    pub governing: NodeRef,
    pub governing_name: String,
    #[serde(default)]
    pub lost: bool,
}

/// What applying the plan does to a sheet.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SheetChange {
    /// A sheet is made for these members.
    New,
    /// The sheet already covers exactly these members.
    Keep,
    /// An existing sheet is moved to cover these members.
    Change,
}

/// One sheet of the plan.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PlannedSheetDto {
    pub method: String,
    pub method_name: String,
    pub role: String,
    pub title: String,
    pub change: SheetChange,
    /// The existing sheet kept or changed.
    #[serde(default)]
    pub check: Option<NodeRef>,
    /// Governing first.
    pub members: Vec<CoveredDto>,
    pub envelope: Vec<EnvelopeDto>,
}

/// A slot left alone: a check made by hand, or an issued sheet, fills it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PinnedDto {
    pub thing: NodeRef,
    pub name: String,
    pub role: String,
    pub method: String,
    pub check: NodeRef,
    pub why: String,
}

/// A slot whose numbers could not be read (a member that spans nothing).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UnreadDto {
    pub thing: NodeRef,
    pub name: String,
    pub role: String,
    pub method: String,
    pub why: String,
}

/// What `POST /projects/{id}/sheets` would do, and the rule it used.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SheetPlanDto {
    pub rule: SheetRuleDto,
    /// The rule node's version, for saving it back.
    pub rule_revision: u64,
    pub sheets: Vec<PlannedSheetDto>,
    /// Sheets the grouper made that would cover nothing: deleted.
    pub retire: Vec<NodeRef>,
    pub pinned: Vec<PinnedDto>,
    pub unread: Vec<UnreadDto>,
}

impl SheetPlanDto {
    /// Applying this plan changes nothing.
    pub fn settled(&self) -> bool {
        self.retire.is_empty() && self.sheets.iter().all(|s| s.change == SheetChange::Keep)
    }
}

/// What applying the plan did.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SheetRunDto {
    pub created: Vec<NodeRef>,
    pub changed: Vec<NodeRef>,
    pub kept: Vec<NodeRef>,
    pub retired: Vec<NodeRef>,
    /// Sheets that could not be made or moved, with why.
    pub failed: Vec<(String, String)>,
    /// Plans applied: more than one when loads arriving from sheets made in
    /// one pass regrouped the members they feed.
    pub passes: u32,
}

/// The members one sheet covers, for the sheet's own page.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CoversDto {
    pub check: NodeRef,
    /// The grouper made it (it may be regrouped).
    pub grouped: bool,
    pub members: Vec<CoveredDto>,
    pub envelope: Vec<EnvelopeDto>,
}

/// A project's rule as saved, with its version (send it back as `?version=`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SheetRuleState {
    pub rule: SheetRuleDto,
    pub revision: u64,
}

/// One alternate a sheet offers (ADR 0079), checked with the sheet's own
/// inputs when read.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AlternateDto {
    /// The shared option node (None on a row not saved yet).
    #[serde(default)]
    pub option: Option<NodeRef>,
    /// The method's choice fields, by name.
    pub choice: Value,
    /// As a schedule names it.
    pub label: String,
    /// Worst governing ratio (NaN when it cannot be checked).
    pub ratio: f64,
    pub passes: bool,
    #[serde(default)]
    pub governing: Vec<Governing>,
    /// Why it could not be checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A sheet's offer, with its revision (send it back as `?version=`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct AlternatesState {
    pub alternates: Vec<AlternateDto>,
    pub revision: u64,
}

/// A sheet offers at most this many alternates.
pub const MAX_ALTERNATES: usize = 6;

/// The whole offer, in order: each an object of the method's choice fields.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SetAlternates {
    pub alternates: Vec<Value>,
}

/// The families a sheet's sizing table tries (ADR 0080), in order, each a
/// value the method defines, with its revision. `set` is false while the
/// sheet has never been given any (the screen then uses its defaults).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct TriesState {
    pub tries: Vec<Value>,
    #[serde(default)]
    pub set: bool,
    pub revision: u64,
}

/// Replace a sheet's tries, in order.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SetTries {
    pub tries: Vec<Value>,
}

/// One sheet on a schedule.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ScheduleRowDto {
    pub calc: NodeRef,
    pub title: String,
    /// The members it covers (`check.of`), by mark or name.
    pub marks: Vec<String>,
    /// The sheet's own choice.
    pub chosen: String,
    pub ratio: f64,
    pub passes: Option<bool>,
    pub stale: bool,
    pub alternates: Vec<AlternateDto>,
}

/// The sheets of one method.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ScheduleGroupDto {
    pub method: String,
    pub name: String,
    pub rows: Vec<ScheduleRowDto>,
}

/// A project's schedules: every method that names a choice.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ScheduleDto {
    pub groups: Vec<ScheduleGroupDto>,
}

/// A calc's page as a bigraph (ADR 0100), and every formula on it
/// computed again (the dual run). Derived on read; never stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageDto {
    pub calc: NodeRef,
    pub page: ses_calc::page::Page,
    pub checks: Vec<ses_codes::page_check::Agreement>,
    /// The page run as a graph from its inputs (ADR 0105), when the method
    /// has kernels for its sealed nodes.
    #[serde(default)]
    pub run: Option<PageRunDto>,
}

/// What running the page graph gave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageRunDto {
    /// Compute node ids, wave by wave (each wave runs side by side).
    pub waves: Vec<Vec<String>>,
    /// Node -> why it did not run.
    pub failed: std::collections::BTreeMap<String, String>,
    /// Value -> what the run gave, where it is not what the Rust gave.
    pub differs: std::collections::BTreeMap<String, Option<f64>>,
}
