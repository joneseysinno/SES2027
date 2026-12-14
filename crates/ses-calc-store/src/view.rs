//! Calculations as a part of the node editor's graph (ADR 0038, step G2).
//!
//! One card per calc. Its wires are what it read (`calc.input`) and the
//! shared values it is tied to (`calc.link`). Axes: flow order (a calc that
//! reads another calc sits after it) and check status.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::describe::{AxisDecl, AxisValue, GraphPart, GraphSource, LinkDecl, NodeInfo, Tone};
use ses_ports::{NodeRef, Principal, SesResult};

use crate::dto::CalcNodeDto;
use crate::kinds;
use crate::store::CalcStore;

/// The suite that shows calcs.
pub const SUITE: &str = "analysis";

/// Axis ids this source fills.
pub mod axes {
    /// 0 for a calc that reads no other calc, then one more per step.
    pub const FLOW_ORDER: &str = "flow_order";
    /// Fails, stale, no check, OK (worst first).
    pub const CHECK_STATUS: &str = "check_status";
}

fn status(calc: &CalcNodeDto) -> (AxisValue, Tone) {
    match (calc.passes, calc.stale) {
        (Some(false), _) => (AxisValue::rank(0, "Fails"), Tone::Bad),
        (_, true) => (AxisValue::rank(1, "Stale"), Tone::Warn),
        (None, false) => (AxisValue::rank(2, "No check"), Tone::Neutral),
        (Some(true), false) => (AxisValue::rank(3, "OK"), Tone::Good),
    }
}

/// Steps from a calc that reads no other calc. A cycle stops counting.
fn order(reads: &BTreeMap<NodeRef, BTreeSet<NodeRef>>) -> BTreeMap<NodeRef, i64> {
    fn depth(
        n: NodeRef,
        reads: &BTreeMap<NodeRef, BTreeSet<NodeRef>>,
        memo: &mut BTreeMap<NodeRef, i64>,
        stack: &mut BTreeSet<NodeRef>,
    ) -> i64 {
        if let Some(d) = memo.get(&n) {
            return *d;
        }
        if !stack.insert(n) {
            return 0;
        }
        let d = reads
            .get(&n)
            .into_iter()
            .flatten()
            .map(|s| depth(*s, reads, memo, stack) + 1)
            .max()
            .unwrap_or(0);
        stack.remove(&n);
        memo.insert(n, d);
        d
    }
    let mut memo = BTreeMap::new();
    for n in reads.keys() {
        depth(*n, reads, &mut memo, &mut BTreeSet::new());
    }
    memo
}

impl GraphSource for CalcStore {
    fn suite(&self) -> &'static str {
        SUITE
    }

    fn link_kinds(&self) -> Vec<LinkDecl> {
        vec![
            LinkDecl::new(kinds::INPUT, SUITE, "Reads", "source", "consumer"),
            LinkDecl::new(kinds::LINK, SUITE, "Is", "source", "consumer"),
            LinkDecl::new(kinds::CHECK_OF, SUITE, "Checks", "check", "thing"),
        ]
    }

    fn axes(&self) -> Vec<AxisDecl> {
        vec![
            AxisDecl::new(axes::FLOW_ORDER, "Flow order"),
            AxisDecl::new(axes::CHECK_STATUS, "Check status"),
        ]
    }

    fn follow(&self, _project: NodeRef, part: &GraphPart) -> Vec<String> {
        part.nodes.keys().map(crate::keys::node).collect()
    }

    fn part(&self, p: &Principal, project: NodeRef) -> SesResult<GraphPart> {
        let calcs = self.list(p, project)?;
        let ids: BTreeSet<NodeRef> = calcs.iter().map(|c| c.id).collect();
        let mut part = GraphPart::default();
        let mut reads: BTreeMap<NodeRef, BTreeSet<NodeRef>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for calc in &calcs {
            reads.entry(calc.id).or_default();
            // What it checks: the thing is another suite's node.
            for edge in self.graph().edges_at(&calc.id, Some(kinds::CHECK_OF))? {
                if edge.role("check") == Some(calc.id) && seen.insert(edge.id) {
                    part.links.push(edge);
                }
            }
            for kind in [kinds::INPUT, kinds::LINK] {
                for edge in self.graph().edges_at(&calc.id, Some(kind))? {
                    if edge.role("consumer") != Some(calc.id) {
                        continue;
                    }
                    if let Some(source) = edge.role("source")
                        && ids.contains(&source)
                    {
                        reads.entry(calc.id).or_default().insert(source);
                    }
                    if seen.insert(edge.id) {
                        part.links.push(edge);
                    }
                }
            }
        }
        let order = order(&reads);
        for calc in &calcs {
            let (check, tone) = status(calc);
            let title = if calc.title.is_empty() {
                calc.method_name.clone()
            } else {
                calc.title.clone()
            };
            let step = order.get(&calc.id).copied().unwrap_or(0);
            let info = NodeInfo {
                subtitle: calc.method_name.clone(),
                ..NodeInfo::new(title, SUITE)
            }
            .badge(&check.label, tone)
            .axis(
                axes::FLOW_ORDER,
                AxisValue::rank(step, format!("Step {}", step + 1)),
            )
            .axis(axes::CHECK_STATUS, check)
            .opens_at(format!("/projects/{project}/engineering/runs/{}", calc.id));
            part.nodes.insert(calc.id, info);
        }
        Ok(part)
    }
}
