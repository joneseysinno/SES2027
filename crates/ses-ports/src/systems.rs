//! What the building's assemblies do together, and how another suite asks
//! for it (ADR 0144).
//!
//! A wall is an assembly. It is in a system when it is linked to one: a
//! bearing wall is in the bearing system, a shear wall in the lateral one,
//! and a wall may be in both. The drafting suite owns the links; the
//! analysis suite asks for everything in a system through [`SystemSource`].

use serde::{Deserialize, Serialize};

use crate::error::SesResult;
use crate::node::NodeRef;

/// Which system: the id of one the libraries ship (`bearing`), or the node
/// of one a person named (ADR 0188). Never shown.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SystemFunction(String);

impl SystemFunction {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Carries gravity load down.
    pub fn bearing() -> Self {
        Self::new("bearing")
    }

    /// Resists wind and earthquake.
    pub fn lateral() -> Self {
        Self::new("lateral")
    }

    pub fn id(&self) -> &str {
        &self.0
    }
}

/// One assembly or member in a system.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemThing {
    pub thing: NodeRef,
    pub name: String,
    /// Its kind path (`wall`, `member/beam`).
    pub kind: String,
}

/// A system and everything in it, by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildingSystem {
    pub function: SystemFunction,
    pub name: String,
    /// What it does, for a tip.
    pub about: String,
    /// The shipped system it works as: itself, unless a person named it.
    pub like: SystemFunction,
    pub things: Vec<SystemThing>,
}

/// Reads a project's systems. The caller checks who may see the project.
pub trait SystemSource: Send + Sync {
    /// Every system, the shipped ones first; one nothing is in comes back
    /// empty.
    fn systems(&self, project: NodeRef) -> SesResult<Vec<BuildingSystem>>;
}

/// No drawn model anywhere (tests, or a server without drafting).
pub struct NoSystems;

impl SystemSource for NoSystems {
    fn systems(&self, _: NodeRef) -> SesResult<Vec<BuildingSystem>> {
        Ok(Vec::new())
    }
}
