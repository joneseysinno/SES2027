//! Prototypes as bigraphs (ADR 0102): every shipped prototype is a
//! well-formed bigraph, repeats are pattern nodes, formulas are `reads`
//! links, held prototypes nest, kinds are open names, and connections
//! are reaction rules that offer the same details as before.

use ses_bigraph::PATTERN;
use ses_system::bigraph::{controls, kind_name, links, of_proto, rule_of};
use ses_system::{KindRef, ProtoRef, builtin, builtin_protos};

#[test]
fn every_shipped_prototype_is_a_bigraph() {
    let protos = builtin_protos().unwrap();
    for id in protos.protos.keys() {
        let g = of_proto(&protos, id, 3).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(g.roots().len(), 1, "{id}: one region");
        assert_eq!(g.nodes[0].control, controls::PROTOTYPE);
        assert!(
            g.open_names().iter().all(|n| n.starts_with("kind:")),
            "{id}"
        );
    }
}

#[test]
fn repeats_are_patterns_and_formulas_read_values() {
    let protos = builtin_protos().unwrap();
    // The first prototype with a repeat rule and a formula value.
    let (id, g) = protos
        .protos
        .keys()
        .filter_map(|id| of_proto(&protos, id, 1).ok().map(|g| (id.clone(), g)))
        .find(|(_, g)| {
            g.nodes
                .iter()
                .any(|n| n.control == PATTERN && n.fields["rule"].starts_with("repeat"))
                && g.links.iter().any(|l| {
                    l.kind == links::READS && g.nodes[l.points[0].node].control == controls::VALUE
                })
        })
        .expect("a prototype with a repeat and a formula");
    let pattern = g
        .nodes
        .iter()
        .position(|n| n.control == PATTERN && n.fields["rule"].starts_with("repeat"))
        .unwrap();
    // The repeat reads the value it repeats by.
    assert!(
        g.links_at(pattern)
            .iter()
            .any(|l| g.links[*l].kind == links::READS),
        "{id}: the pattern reads its spacing"
    );
    // Its kind is an open name.
    assert!(
        g.links_at(pattern)
            .iter()
            .any(|l| g.links[*l].name == Some(kind_name(&g.nodes[pattern].sort)))
    );
}

#[test]
fn a_connection_that_holds_parts_nests_them() {
    let protos = builtin_protos().unwrap();
    let id = protos
        .protos
        .iter()
        .find(|(_, p)| !p.uses.is_empty())
        .map(|(id, _)| id.clone())
        .expect("a prototype that holds another");
    let g = of_proto(&protos, &id, 2).unwrap();
    let holds = g
        .nodes
        .iter()
        .position(|n| n.control == controls::HOLDS)
        .unwrap();
    let inner = g.children(holds);
    assert_eq!(inner.len(), 1, "{id}: the held prototype sits inside");
    assert_eq!(g.nodes[inner[0]].control, controls::PROTOTYPE);
    // Not nested at depth 0.
    let flat = of_proto(&protos, &id, 0).unwrap();
    let h = flat
        .nodes
        .iter()
        .position(|n| n.control == controls::HOLDS)
        .unwrap();
    assert!(flat.children(h).is_empty());
}

#[test]
fn details_as_rules_offer_what_they_did() {
    let protos = builtin_protos().unwrap();
    let kinds = builtin().unwrap();
    // Every detail's own join kinds: its rule fits them both ways round.
    let mut n = 0;
    for id in protos.protos.keys() {
        let r = protos.resolve(id).unwrap();
        let Some(rule) = rule_of(&r) else { continue };
        n += 1;
        let (a, b) = (
            KindRef::new(rule.ends[0].sort.clone()),
            KindRef::new(rule.ends[1].sort.clone()),
        );
        let fwd = protos.connections_for(&kinds, &a, &b);
        assert!(
            fwd.iter()
                .any(|(p, ra, rb)| p == id && ra == &rule.ends[0].role && rb == &rule.ends[1].role),
            "{id}"
        );
        if kinds.is_a(&a, &b) || kinds.is_a(&b, &a) {
            // Either end takes either port: the first order fits first.
            continue;
        }
        let back = protos.connections_for(&kinds, &b, &a);
        assert!(
            back.iter()
                .any(|(p, ra, rb)| p == id && ra == &rule.ends[1].role && rb == &rule.ends[0].role),
            "{id} the other way"
        );
    }
    assert!(n > 10, "{n} details");
    assert_eq!(
        rule_of(&protos.resolve(&ProtoRef::new("wall/wood-2x6-16")).unwrap()),
        None
    );
}
