//! Where a thing sits: system, assembly, element, part.
//!
//! A system may hold systems (a whole holds its parts of the same rank).
//! These four words are the core's ranks. They are not a domain.

use serde::{Deserialize, Serialize};

/// A thing's rank. Declared smallest first so ordering matches rank.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Part,
    Element,
    Assembly,
    System,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Part, Level::Element, Level::Assembly, Level::System];

    pub fn name(self) -> &'static str {
        match self {
            Level::Part => "part",
            Level::Element => "element",
            Level::Assembly => "assembly",
            Level::System => "system",
        }
    }

    pub fn from_name(s: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.name() == s)
    }

    /// `self` may contain `child`, including another thing of the same rank.
    pub fn may_contain(self, child: Level) -> bool {
        self >= child
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_may_hold_a_system_and_a_part_may_not_hold_one() {
        assert!(Level::System.may_contain(Level::System));
        assert!(Level::System.may_contain(Level::Part));
        assert!(Level::Part.may_contain(Level::Part));
        assert!(!Level::Part.may_contain(Level::System));
        assert!(!Level::Element.may_contain(Level::Assembly));
    }

    #[test]
    fn names_round_trip() {
        for level in Level::ALL {
            assert_eq!(Level::from_name(level.name()), Some(level));
        }
    }
}
