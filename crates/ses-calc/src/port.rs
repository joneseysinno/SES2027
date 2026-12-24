use serde::{Deserialize, Serialize};

/// What flows through a port. Two ports connect only when their kinds match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortKind {
    /// A project's design criteria (`ses_criteria::DesignCriteria`).
    Criteria,
    /// Unfactored load effects by case (`ses_check::CaseLoads`).
    CaseLoads,
    /// Any other JSON value; the port's name says what.
    Json,
}

/// One named slot of a method. The method's own literal inputs are not a
/// port; ports are what *other nodes* can feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port {
    pub name: &'static str,
    pub kind: PortKind,
    /// Shown in the UI next to the binding.
    pub label: &'static str,
    /// A required port with nothing bound makes the method refuse to run.
    /// An optional one evaluates with the kind's default (no load, default
    /// criteria).
    pub required: bool,
}

impl Port {
    pub const fn optional(name: &'static str, kind: PortKind, label: &'static str) -> Self {
        Self {
            name,
            kind,
            label,
            required: false,
        }
    }

    pub const fn required(name: &'static str, kind: PortKind, label: &'static str) -> Self {
        Self {
            name,
            kind,
            label,
            required: true,
        }
    }

    /// The conventional criteria input: most methods read the project's.
    pub const CRITERIA: Port = Port::optional("criteria", PortKind::Criteria, "Design criteria");
}

/// What a method passes on along a flow (system-core step 8): a quantity
/// and where it sits in the method's result. A check downstream that reads
/// `flow.<quantity>` gets the sum of every upstream check's pass. Each pass
/// is unfactored, so the reader applies its own combinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pass {
    pub quantity: &'static str,
    /// JSON pointer into the result.
    pub path: &'static str,
    pub kind: PortKind,
    /// Set when `path` is a list with one entry per receiver: each flow end
    /// takes the entry whose `key` field equals its port name (a wall line's
    /// label), not the whole list.
    pub key: Option<&'static str>,
}

impl Pass {
    pub const fn new(quantity: &'static str, path: &'static str, kind: PortKind) -> Self {
        Self { quantity, path, kind, key: None }
    }

    pub const fn keyed(quantity: &'static str, path: &'static str, key: &'static str, kind: PortKind) -> Self {
        Self { quantity, path, kind, key: Some(key) }
    }
}

/// Wire form of a [`Port`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortInfo {
    pub name: String,
    pub kind: PortKind,
    pub label: String,
    pub required: bool,
}

impl From<&Port> for PortInfo {
    fn from(p: &Port) -> Self {
        Self {
            name: p.name.to_string(),
            kind: p.kind,
            label: p.label.to_string(),
            required: p.required,
        }
    }
}

/// A literal input that may instead come from a shared value in the graph
/// (the project's f′c, a surface's snow load). The method still reads it
/// as an ordinary input; the store writes the linked value into `path`
/// before evaluating, and draws the link as a `calc.link` edge, so the
/// value is never copied by hand and the calc goes stale when it changes.
///
/// `concept` names a quantity concept in the code library (`ses-codes`):
/// a link is accepted only when the value denotes the same concept, and is
/// converted from the value's unit to `unit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkField {
    /// JSON pointer into the method's input (`/wall/fc`).
    pub path: &'static str,
    pub label: &'static str,
    pub concept: &'static str,
    /// The unit the method reads the input in.
    pub unit: &'static str,
    /// Linked by itself when a calc is created blank and the project has
    /// exactly one value of this concept. `false` (see [`Self::manual`])
    /// for inputs that usually differ from the project value, such as a
    /// crane pad's bearing on temporary mats.
    pub auto: bool,
    /// Not empty for a link to a project *pick* (ADR 0047): `concept` is
    /// then the criterion id (`roof_diaphragm`) and each pair maps one of
    /// its options to the input's own choice id (`semi_rigid` ->
    /// `envelope`). An option with no pair leaves the input as typed.
    pub choices: &'static [(&'static str, &'static str)],
    /// The input is a value of the site or the building that the method
    /// cannot do without, so blank is never read as zero (see
    /// [`Self::needed`]).
    pub needed: bool,
}

impl LinkField {
    pub const fn new(
        path: &'static str,
        label: &'static str,
        concept: &'static str,
        unit: &'static str,
    ) -> Self {
        Self {
            path,
            label,
            concept,
            unit,
            auto: true,
            choices: &[],
            needed: false,
        }
    }

    /// A choice input that follows a project pick: `criterion` is a
    /// criteria library id, `choices` maps its options to the input's.
    pub const fn pick(
        path: &'static str,
        label: &'static str,
        criterion: &'static str,
        choices: &'static [(&'static str, &'static str)],
    ) -> Self {
        Self {
            path,
            label,
            concept: criterion,
            unit: "",
            auto: true,
            choices,
            needed: false,
        }
    }

    pub const fn is_pick(&self) -> bool {
        !self.choices.is_empty()
    }

    /// The input's choice for `option` of the linked pick.
    pub fn choice_for(&self, option: &str) -> Option<&'static str> {
        self.choices.iter().find(|(o, _)| *o == option).map(|(_, c)| *c)
    }

    /// Offer the link, but only make it when the engineer asks.
    pub const fn manual(mut self) -> Self {
        self.auto = false;
        self
    }

    /// Whether a sheet still at its starting number here takes the project's
    /// value when there is one (ADR 0170). A dead or live load does not: the
    /// first surface a project gets is not the one this member carries.
    pub fn follows(&self) -> bool {
        self.auto && !matches!(self.concept, "load.dead" | "load.live")
    }

    /// Whenever this input is left blank and the project has exactly one
    /// value of the concept, the store links it, also on a sheet that is
    /// older than the value (ADR 0169). The input must be optional, and
    /// where the project has no value the method says it is missing and does
    /// not pass. Zero is a number the engineer typed.
    pub const fn needed(mut self) -> Self {
        self.needed = true;
        self
    }
}

/// Wire form of a [`LinkField`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkFieldInfo {
    pub path: String,
    pub label: String,
    pub concept: String,
    pub unit: String,
    #[serde(default)]
    pub auto: bool,
    /// The input follows a project pick, not a number.
    #[serde(default)]
    pub pick: bool,
}

impl From<&LinkField> for LinkFieldInfo {
    fn from(f: &LinkField) -> Self {
        Self {
            path: f.path.to_string(),
            label: f.label.to_string(),
            concept: f.concept.to_string(),
            unit: f.unit.to_string(),
            auto: f.auto,
            pick: f.is_pick(),
        }
    }
}
