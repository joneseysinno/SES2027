//! A flow carries a quantity from one port to others.
//!
//! Checks run in waves along the flows that are passed in. A thing is ready
//! when every thing that flows into it is in an earlier wave. A wave's
//! things do not depend on each other, so they can run together. A cycle
//! is returned in `loops` and is not placed in a wave. Filter by quantity
//! before calling [`waves`] when one quantity should not wait on another.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::thing::ThingId;

/// The quantity a flow carries. The id is data (`force`, `torque`, …).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Quantity(String);

impl Quantity {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Quantity {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

/// How a flow with several ends shares the quantity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Share {
    /// Every end gets the whole quantity: what the source passes on is
    /// already per end (a reaction at each support).
    Each,
    Tributary,
    Stiffness,
    Equal,
    /// Ends that receive the same thing share it by their length along x
    /// (`size.x`): the things on one grid line share that line's entry.
    Length,
}

/// One end of a flow: a thing and the port name on it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub thing: ThingId,
    pub name: String,
}

impl Port {
    pub fn new(thing: impl Into<ThingId>, name: impl Into<String>) -> Self {
        Self {
            thing: thing.into(),
            name: name.into(),
        }
    }
}

/// One flow. `to` may name many ports: every one of them waits on `from`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flow {
    pub quantity: Quantity,
    pub from: Port,
    pub to: Vec<Port>,
    pub share: Share,
}

/// Waves in order, then the things that sit on a cycle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WavePlan {
    pub waves: Vec<Vec<ThingId>>,
    pub loops: Vec<ThingId>,
}

/// Topological waves of the things named by `flows`.
///
/// Things that no flow names are absent. Within a wave, ids are sorted.
pub fn waves(flows: &[Flow]) -> WavePlan {
    let mut deps: BTreeMap<ThingId, BTreeSet<ThingId>> = BTreeMap::new();
    for flow in flows {
        deps.entry(flow.from.thing.clone()).or_default();
        for to in &flow.to {
            deps.entry(to.thing.clone())
                .or_default()
                .insert(flow.from.thing.clone());
        }
    }
    let mut placed = BTreeSet::new();
    let mut plan = Vec::new();
    loop {
        let ready: Vec<ThingId> = deps
            .iter()
            .filter(|(id, waiting)| {
                !placed.contains(*id) && waiting.iter().all(|d| placed.contains(d))
            })
            .map(|(id, _)| id.clone())
            .collect();
        if ready.is_empty() {
            break;
        }
        for id in &ready {
            placed.insert(id.clone());
        }
        plan.push(ready);
    }
    let loops = deps
        .keys()
        .filter(|id| !placed.contains(*id))
        .cloned()
        .collect();
    WavePlan { waves: plan, loops }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> ThingId {
        ThingId::new(s)
    }

    fn flow(from: &str, to: &[&str]) -> Flow {
        Flow {
            quantity: Quantity::new("q"),
            from: Port::new(from, "out"),
            to: to.iter().map(|t| Port::new(*t, "in")).collect(),
            share: Share::Equal,
        }
    }

    #[test]
    fn a_three_thing_chain_is_three_waves() {
        let plan = waves(&[flow("a", &["b"]), flow("b", &["c"])]);
        assert!(plan.loops.is_empty());
        assert_eq!(
            plan.waves,
            vec![vec![id("a")], vec![id("b")], vec![id("c")]]
        );
    }

    #[test]
    fn a_loop_is_flagged_and_an_upstream_thing_still_runs() {
        let plan = waves(&[flow("a", &["b"]), flow("b", &["a"])]);
        assert!(plan.waves.is_empty());
        assert_eq!(plan.loops, vec![id("a"), id("b")]);

        let plan = waves(&[flow("a", &["b"]), flow("b", &["c"]), flow("c", &["b"])]);
        assert_eq!(plan.waves, vec![vec![id("a")]]);
        assert_eq!(plan.loops, vec![id("b"), id("c")]);
    }

    #[test]
    fn one_flow_to_two_things_puts_them_in_one_wave() {
        let plan = waves(&[flow("a", &["c", "b"]), flow("b", &["d"]), flow("c", &["d"])]);
        assert!(plan.loops.is_empty());
        assert_eq!(
            plan.waves,
            vec![vec![id("a")], vec![id("b"), id("c")], vec![id("d")]]
        );
    }

    #[test]
    fn a_thing_that_flows_to_itself_is_a_loop() {
        let plan = waves(&[flow("a", &["a"])]);
        assert!(plan.waves.is_empty());
        assert_eq!(plan.loops, vec![id("a")]);
    }
}
