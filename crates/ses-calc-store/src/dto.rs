//! Wire types for `/api/calc`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_calc::{Governing, MethodVersion};
use ses_ports::NodeRef;

#[derive(Debug, Clone, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveNode {
    #[serde(default)]
    pub title: String,
    pub input: Value,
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
