//! Axes: every axis is a meaning the person picks.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
pub use ses_ports::describe::AxisValue;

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
