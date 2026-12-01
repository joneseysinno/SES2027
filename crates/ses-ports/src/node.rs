use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Number of base-128 digits in a node address.
pub const ADDR_DIGITS: usize = 8;
/// Node addresses are 56 bits: eight digits of seven bits each.
///
/// infinite-db 0.4.0 keys its endpoint index with 7 bits per coordinate, so a
/// node coordinate above 127 would collapse into another node's index row.
/// Addresses are therefore spread across eight small coordinates.
pub const ADDR_BITS: u32 = 7 * ADDR_DIGITS as u32;
pub const ADDR_MAX: u64 = (1u64 << ADDR_BITS) - 1;

/// The public identity of a node. Other suites may store and pass this value;
/// they may not read the node's private payload.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeRef {
    pub space: u16,
    pub addr: u64,
}

impl NodeRef {
    pub const fn new(space: u16, addr: u64) -> Self {
        Self { space, addr }
    }

    /// The address as eight base-128 coordinates (least significant first).
    pub fn digits(&self) -> [u32; ADDR_DIGITS] {
        let mut out = [0u32; ADDR_DIGITS];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = ((self.addr >> (7 * i)) & 0x7f) as u32;
        }
        out
    }

    pub fn from_digits(space: u16, digits: &[u32]) -> Option<Self> {
        if digits.len() < ADDR_DIGITS {
            return None;
        }
        let mut addr = 0u64;
        for (i, d) in digits.iter().take(ADDR_DIGITS).enumerate() {
            if *d > 0x7f {
                return None;
            }
            addr |= (*d as u64) << (7 * i);
        }
        Some(Self { space, addr })
    }

    pub fn is_in(&self, space: SpaceDecl) -> bool {
        self.space == space.id
    }
}

impl fmt::Display for NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:014x}", self.space, self.addr)
    }
}

impl fmt::Debug for NodeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid node reference: {0}")]
pub struct ParseNodeRefError(pub String);

impl FromStr for NodeRef {
    type Err = ParseNodeRefError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || ParseNodeRefError(s.to_string());
        let (space, addr) = s.split_once('.').ok_or_else(bad)?;
        let space: u16 = space.parse().map_err(|_| bad())?;
        let addr = u64::from_str_radix(addr, 16).map_err(|_| bad())?;
        if addr > ADDR_MAX {
            return Err(bad());
        }
        Ok(Self { space, addr })
    }
}

impl Serialize for NodeRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for NodeRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// A space a suite stores nodes in. Ids are assigned centrally below so two
/// suites can never claim the same one; the graph rejects duplicates at start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpaceDecl {
    pub id: u16,
    pub name: &'static str,
}

impl SpaceDecl {
    pub const fn new(id: u16, name: &'static str) -> Self {
        Self { id, name }
    }
}

/// Registry of every space id in use. A new suite adds its spaces here.
///
/// Ids must stay below 127: the endpoint index also keeps only seven bits of
/// the space id. Id 127 is reserved for the graph's own edge space.
pub mod spaces {
    use super::SpaceDecl;

    pub const MAX_SPACE_ID: u16 = 126;
    pub const EDGE_SPACE_ID: u16 = 127;

    // Shared spaces whose NodeRef format every suite may use.
    pub const PERSON: SpaceDecl = SpaceDecl::new(1, "person");
    pub const CLIENT: SpaceDecl = SpaceDecl::new(3, "client");
    pub const PROJECT: SpaceDecl = SpaceDecl::new(4, "project");

    // Owned by the server's auth module.
    pub const SESSION: SpaceDecl = SpaceDecl::new(2, "session");

    // Owned by the project suite.
    pub const TASK: SpaceDecl = SpaceDecl::new(5, "task");
    pub const TIME_ENTRY: SpaceDecl = SpaceDecl::new(6, "time_entry");
    pub const ACTIVITY: SpaceDecl = SpaceDecl::new(7, "activity");

    // Owned by the invoice suite.
    pub const RATE: SpaceDecl = SpaceDecl::new(8, "rate");
    pub const INVOICE: SpaceDecl = SpaceDecl::new(10, "invoice");
    pub const INVOICE_LINE: SpaceDecl = SpaceDecl::new(11, "invoice_line");
    pub const PAYMENT: SpaceDecl = SpaceDecl::new(12, "payment");

    // Owned by the analysis suite.
    pub const ANALYSIS_RUN: SpaceDecl = SpaceDecl::new(9, "analysis_run");
    pub const ANALYSIS_CRITERIA: SpaceDecl = SpaceDecl::new(13, "analysis_criteria");
    pub const ANALYSIS_SURFACE: SpaceDecl = SpaceDecl::new(14, "analysis_surface");
    pub const ANALYSIS_REVISION: SpaceDecl = SpaceDecl::new(19, "analysis_revision");

    // Owned by the planning suite.
    pub const PLAN_TEMPLATE: SpaceDecl = SpaceDecl::new(15, "plan_template");
    pub const PLAN: SpaceDecl = SpaceDecl::new(16, "plan");

    // Project suite: a person's running timer.
    pub const TIMER: SpaceDecl = SpaceDecl::new(17, "timer");

    // Invoice suite: the office rate schedule (rates by type of work).
    pub const RATE_SCHEDULE: SpaceDecl = SpaceDecl::new(18, "rate_schedule");

    // Owned by the drafting suite: one assembly (its parts' fields) per node.
    pub const DRAFT_ASSEMBLY: SpaceDecl = SpaceDecl::new(20, "draft_assembly");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_round_trip() {
        let n = NodeRef::new(4, 0x00ab_cdef_0123_4567 & ADDR_MAX);
        let back = NodeRef::from_digits(4, &n.digits()).unwrap();
        assert_eq!(n, back);
        assert!(n.digits().iter().all(|d| *d <= 127));
    }

    #[test]
    fn string_round_trip() {
        let n = NodeRef::new(12, 0x1234_5678_9abc);
        let s = n.to_string();
        assert_eq!(s.parse::<NodeRef>().unwrap(), n);
        let json = serde_json::to_string(&n).unwrap();
        assert_eq!(serde_json::from_str::<NodeRef>(&json).unwrap(), n);
    }

    #[test]
    fn rejects_oversized_address() {
        assert!("4.ffffffffffffff".parse::<NodeRef>().is_ok());
        assert!("4.fffffffffffffff".parse::<NodeRef>().is_err());
    }
}
