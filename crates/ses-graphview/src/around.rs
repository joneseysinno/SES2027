//! One node and everything one step from it ([`Around`]): what a person
//! sees when they ask a node for its relationships, from any screen (the
//! drafting window's right click first).
//!
//! It reads the same suite parts the scene does, so a person sees only
//! what each suite lets them see, and every word comes from a declaration:
//! a link reads "this bears on that" from this node's side, or "that
//! check checks this" from the other's. No inverse words are
//! made up.

use std::collections::BTreeSet;

use ses_ports::NodeRef;
use ses_ports::describe::{Around, GraphPart, LinkDecl, Near, NearLink};

use crate::assemble::assemble;

/// The neighbourhood of `node` in the merged parts. Links are sorted by
/// label, then by the other node's title, so a list reads the same each
/// time.
pub fn around(parts: &[GraphPart], decls: &[LinkDecl], node: NodeRef) -> Around {
    let all = assemble(parts);
    let near = |n: NodeRef| Near {
        node: n,
        info: all.nodes.get(&n).cloned(),
    };

    // What it sits in, innermost first; a cycle stops the climb.
    let mut within = Vec::new();
    let mut seen = BTreeSet::from([node]);
    let mut at = node;
    while let Some(parent) = all.view.parent_of(&at) {
        if !seen.insert(parent) {
            break;
        }
        within.push(near(parent));
        at = parent;
    }
    let mut holds: Vec<Near> = all
        .view
        .children
        .get(&node)
        .into_iter()
        .flatten()
        .map(|c| near(*c))
        .collect();
    holds.sort_by_key(title);

    let mut links = Vec::new();
    let mut edges = BTreeSet::new();
    for part in parts {
        for edge in &part.links {
            if !edge.touches(&node) || !edges.insert(edge.id) {
                continue;
            }
            let decl = decls.iter().find(|d| d.covers(&edge.kind));
            let (outgoing, other, label) = match decl {
                Some(d) => {
                    let from = edge.role(&d.from_role);
                    let to = edge.role(&d.to_role);
                    let label = if d.is_family() {
                        word(&edge.kind)
                    } else {
                        d.label.clone()
                    };
                    match (from, to) {
                        (Some(f), Some(t)) if f == node => (true, t, label),
                        (Some(f), Some(_)) => (false, f, label),
                        _ => {
                            let Some(o) = other_end(edge, node) else {
                                continue;
                            };
                            (edge.subject() == Some(node), o, label)
                        }
                    }
                }
                None => {
                    let Some(o) = other_end(edge, node) else {
                        continue;
                    };
                    (edge.subject() == Some(node), o, word(&edge.kind))
                }
            };
            links.push(NearLink {
                edge: edge.id,
                kind: edge.kind.clone(),
                label,
                outgoing,
                other: near(other),
            });
        }
    }
    links.sort_by(|a, b| {
        a.label
            .cmp(&b.label)
            .then_with(|| title(&a.other).cmp(&title(&b.other)))
    });
    Around {
        node,
        info: all.nodes.get(&node).cloned(),
        within,
        holds,
        links,
    }
}

fn title(n: &Near) -> String {
    n.info
        .as_ref()
        .map(|i| i.title.clone())
        .unwrap_or_else(|| n.node.to_string())
}

fn other_end(edge: &ses_ports::Edge, node: NodeRef) -> Option<NodeRef> {
    edge.endpoints.iter().map(|e| e.node).find(|n| *n != node)
}

/// A kind no one labelled, as words: `rel.bears_on` reads "Bears on".
fn word(kind: &str) -> String {
    let last = kind.rsplit('.').next().unwrap_or(kind);
    let mut s = last.replace('_', " ");
    if let Some(c) = s.get(0..1) {
        let up = c.to_uppercase();
        s.replace_range(0..1, &up);
    }
    s
}
