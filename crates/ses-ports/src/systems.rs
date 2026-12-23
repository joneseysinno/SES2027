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

/// What a system is for. A project has at most one system of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemFunction {
    /// Carries gravity load down.
    Bearing,
    /// Resists wind and earthquake.
    Lateral,
}

impl SystemFunction {
    pub const ALL: [SystemFunction; 2] = [SystemFunction::Bearing, SystemFunction::Lateral];

    /// The stored id, never shown.
    pub const fn id(self) -> &'static str {
        match self {
            SystemFunction::Bearing => "bearing",
            SystemFunction::Lateral => "lateral",
        }
    }

    /// The word a screen shows.
    pub const fn word(self) -> &'static str {
        match self {
            SystemFunction::Bearing => "Bearing",
            SystemFunction::Lateral => "Lateral",
        }
    }

    /// What it does, for a tip.
    pub const fn about(self) -> &'static str {
        match self {
            SystemFunction::Bearing => "Carries gravity load down",
            SystemFunction::Lateral => "Resists wind and earthquake",
        }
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
    pub things: Vec<SystemThing>,
}

/// Reads a project's systems. The caller checks who may see the project.
pub trait SystemSource: Send + Sync {
    /// Every system, in the order of [`SystemFunction::ALL`]; one nothing
    /// is in comes back empty.
    fn systems(&self, project: NodeRef) -> SesResult<Vec<BuildingSystem>>;
}

/// No drawn model anywhere (tests, or a server without drafting).
pub struct NoSystems;

impl SystemSource for NoSystems {
    fn systems(&self, _: NodeRef) -> SesResult<Vec<BuildingSystem>> {
        Ok(Vec::new())
    }
}
