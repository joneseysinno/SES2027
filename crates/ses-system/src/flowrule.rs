//! Which relationships make which flows. A library says it, in data:
//!
//! ```text
//! # relationship  quantity  direction  share
//! rel.bears_on    force     own>to     each
//! rel.supports    force     to>own     each
//! ```
//!
//! `own>to` flows from the thing that holds the relationship to the thing
//! it names; `to>own` the other way. All of one thing's flows of one
//! quantity become one flow to every end (a hyperedge): a thing resting on
//! two others is one flow with two ends.

use std::collections::BTreeMap;

use crate::flow::{Flow, Port, Quantity, Share};
use crate::thing::{Model, ThingId};
use crate::vocab::Meaning;

/// One rule: a relationship meaning makes a flow of a quantity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowRule {
    pub meaning: Meaning,
    pub quantity: Quantity,
    /// True: from the thing that holds the relationship.
    pub from_own: bool,
    pub share: Share,
}

pub fn parse_flow_rules(text: &str) -> Result<Vec<FlowRule>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let at = n + 1;
        let words: Vec<&str> = line.split_whitespace().collect();
        let [rel, quantity, dir, share] = words[..] else {
            return Err(format!(
                "line {at}: a rule is a relationship, a quantity, a direction and a share"
            ));
        };
        let meaning =
            Meaning::from_id(rel).ok_or_else(|| format!("line {at}: no relationship {rel}"))?;
        let from_own = match dir {
            "own>to" => true,
            "to>own" => false,
            _ => {
                return Err(format!(
                    "line {at}: direction is own>to or to>own, not {dir}"
                ));
            }
        };
        let share = match share {
            "each" => Share::Each,
            "equal" => Share::Equal,
            "tributary" => Share::Tributary,
            "stiffness" => Share::Stiffness,
            "length" => Share::Length,
            _ => return Err(format!("line {at}: no share {share}")),
        };
        out.push(FlowRule {
            meaning,
            quantity: Quantity::new(quantity),
            from_own,
            share,
        });
    }
    Ok(out)
}

/// The flows `rules` make in `model`, sorted, one per (source, quantity).
/// The source's port is `out`. An end's port is the relationship's face on
/// the far thing when it names one (a grid line: "braces it at A"),
/// else `in`; a method that passes one entry per receiver keys on it.
pub fn derive_flows(model: &Model, rules: &[FlowRule]) -> Vec<Flow> {
    let mut ends: BTreeMap<(ThingId, Quantity), (Share, Vec<(ThingId, String)>)> = BTreeMap::new();
    for thing in &model.things {
        for rel in &thing.rels {
            for rule in rules.iter().filter(|r| r.meaning == rel.meaning) {
                let (from, to) = if rule.from_own {
                    (thing.id.clone(), rel.to.clone())
                } else {
                    (rel.to.clone(), thing.id.clone())
                };
                if from == to {
                    continue;
                }
                let entry = ends
                    .entry((from, rule.quantity.clone()))
                    .or_insert((rule.share, Vec::new()));
                let port = if rel.face.is_empty() {
                    "in".to_string()
                } else {
                    rel.face.clone()
                };
                if !entry.1.iter().any(|(t, _)| *t == to) {
                    entry.1.push((to, port));
                }
            }
        }
    }
    ends.into_iter()
        .map(|((from, quantity), (share, mut to))| {
            to.sort();
            Flow {
                quantity,
                from: Port::new(from, "out"),
                to: to.into_iter().map(|(t, port)| Port::new(t, port)).collect(),
                share,
            }
        })
        .collect()
}

/// The flows of `now`, a new version of `was`: what the rules make in it,
/// and the ends of `flows` the rules did not make in `was`. A takeoff names
/// the pad under each post itself (ADR 0164), so saving the building again
/// must not cut them apart (ADR 0174). An end no longer in the model goes.
pub fn rederive_flows(was: &Model, flows: &[Flow], now: &Model, rules: &[FlowRule]) -> Vec<Flow> {
    let made = derive_flows(was, rules);
    let mut out = derive_flows(now, rules);
    for flow in flows {
        let same = |f: &&Flow| f.from.thing == flow.from.thing && f.quantity == flow.quantity;
        let ruled = made.iter().find(same);
        let own: Vec<Port> = flow
            .to
            .iter()
            .filter(|p| now.get(&p.thing).is_some() && !ruled.is_some_and(|f| f.to.iter().any(|t| t.thing == p.thing)))
            .cloned()
            .collect();
        if own.is_empty() || now.get(&flow.from.thing).is_none() {
            continue;
        }
        match out.iter_mut().find(|f| f.from.thing == flow.from.thing && f.quantity == flow.quantity) {
            Some(f) => {
                for p in own {
                    if !f.to.iter().any(|t| t.thing == p.thing) {
                        f.to.push(p);
                    }
                }
            }
            None => out.push(Flow { to: own, ..flow.clone() }),
        }
    }
    out
}
