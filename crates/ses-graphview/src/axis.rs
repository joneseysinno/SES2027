//! Axes: every axis is a meaning the person picks.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Where a node sits on one axis. `rank` orders it (a date in days, a
/// wave number, a status step); `label` is what the axis prints and breaks
/// ties. A category with no natural order uses rank 0 and sorts by label.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AxisValue {
    pub rank: i64,
    pub label: String,
}

impl AxisValue {
    pub fn rank(rank: i64, label: impl Into<String>) -> Self {
        Self {
            rank,
            label: label.into(),
        }
    }

    pub fn category(label: impl Into<String>) -> Self {
        Self::rank(0, label)
    }
}

impl Ord for AxisValue {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank
            .cmp(&other.rank)
            .then_with(|| self.label.cmp(&other.label))
    }
}

impl PartialOrd for AxisValue {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Which meaning goes on which screen direction.
///
/// * `x`: columns, one per value, in value order.
/// * `y`: the order inside a column.
/// * `plane`: one plane per value (the stacked view; the flat view shows
///   one plane at a time).
/// * `slice`: axes not on screen, held at a value. A card whose value on a
///   sliced axis differs is out of the slice: its links end in portals.
///
/// An axis id is whatever the suites declared (`"suite"` is always there).
/// An axis left `None` puts everything in one column, one order (by title)
/// or one plane.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AxisMap {
    pub x: Option<String>,
    pub y: Option<String>,
    pub plane: Option<String>,
    #[serde(default)]
    pub slice: BTreeMap<String, AxisValue>,
}

impl AxisMap {
    pub fn xy(x: &str, y: &str) -> Self {
        Self {
            x: Some(x.into()),
            y: Some(y.into()),
            ..Self::default()
        }
    }

    pub fn with_plane(mut self, axis: &str) -> Self {
        self.plane = Some(axis.into());
        self
    }

    pub fn sliced(mut self, axis: &str, at: AxisValue) -> Self {
        self.slice.insert(axis.into(), at);
        self
    }
}

/// The axis id every node has: which suite describes it.
pub const SUITE_AXIS: &str = "suite";
