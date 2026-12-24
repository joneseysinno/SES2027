//! [`ses_ports::lens`] on infinite-db-reader 0.1.1.
//!
//! The reader loads only the spec's spaces and the relationships whose
//! every end stays inside them (`EndScopeSource`), at a sealed cut. Nest and
//! membership kinds are named to the reader's profile as SES's own kinds,
//! each membership with its region. SES writes a relationship subject first
//! (first end = tail), whatever it means, so the profile names, per kind,
//! which role is the container and which the part, and the reader orients
//! by those (reader 0.2.0, feedback R-11). The reader then does
//! the structural work: parents and their conflicts, cycles, enclosure
//! through nesting and membership, regions. Nothing is written back.

use std::collections::{BTreeMap, HashMap, HashSet};

use infinite_db::kind::Polarity;
use infinite_db::{Claim, NodeId, SpaceId};
use infinite_db_reader::cap::{Containment, Enclosure, Regions};
use infinite_db_reader::family::higraph::Higraph;
use infinite_db_reader::source::{Admitted, EndScopeSource};
use infinite_db_reader::{Profile, Selector};
use ses_ports::lens::{HigraphReport, HigraphSpec, HigraphView};
use ses_ports::{GraphError, GraphResult, NodeRef};

use crate::GraphDb;
use crate::claims;

pub(crate) fn read(db: &GraphDb, spec: &HigraphSpec) -> GraphResult<HigraphView> {
    let cut = db.db.seal(crate::SEAL_DEADLINE).map_err(crate::storage)?;
    read_at(db, spec, cut)
}

/// The same read at a cut the caller already holds (a pinned view).
pub(crate) fn read_at(
    db: &GraphDb,
    spec: &HigraphSpec,
    cut: infinite_db::SealedCut,
) -> GraphResult<HigraphView> {
    // Only the spec's spaces and the relationships whose every end is in
    // them (reader R-9), not every relationship in the ledger.
    let loaded = EndScopeSource {
        cut,
        node_scopes: node_scopes(spec),
    }
    .load(&db.db)
    .map_err(|e| GraphError::Storage(e.to_string()))?;
    build(spec, &loaded)
}

pub(crate) fn node_scopes(spec: &HigraphSpec) -> Vec<SpaceId> {
    spec.spaces.iter().map(|s| SpaceId(*s as u64)).collect()
}

/// The view of claims already loaded at a cut, or on a branch.
pub(crate) fn build(spec: &HigraphSpec, loaded: &Admitted) -> GraphResult<HigraphView> {
    let wanted: HashSet<u16> = spec.spaces.iter().copied().collect();
    let mut space_of: HashMap<u128, u16> = HashMap::new();
    let mut adapted: Vec<Claim> = Vec::new();
    let mut links = Vec::new();
    let mut unoriented = 0usize;
    for claim in loaded.claims() {
        if claim.tombstone() {
            continue;
        }
        if claim.scope() != claims::link_scope() {
            if let Ok(space) = u16::try_from(claim.scope().0) {
                space_of.insert(claim.id().raw(), space);
            }
            continue;
        }
        let Some(edge) = claims::edge_from_claim(claim) else {
            continue;
        };
        if !edge
            .endpoints
            .iter()
            .all(|e| wanted.contains(&e.node.space))
        {
            continue;
        }
        for e in &edge.endpoints {
            space_of.insert(e.node.id, e.node.space);
        }
        // The reader turns each nest or membership by its (kind, role)
        // polarity below (reader 0.2.0, R-11); a claim without both roles
        // cannot be placed.
        let has_both = |tail_role: &str, head_role: &str| {
            edge.role(tail_role).is_some() && edge.role(head_role).is_some()
        };
        if let Some(n) = spec.nests.iter().find(|n| n.kind == edge.kind) {
            if has_both(&n.container, &n.part) {
                adapted.push(claim.clone());
            } else {
                unoriented += 1;
            }
        } else if let Some(m) = spec.memberships.iter().find(|m| m.kind == edge.kind) {
            if has_both(&m.blob, &m.member) {
                adapted.push(claim.clone());
            } else {
                unoriented += 1;
            }
        } else if spec.links.contains(&edge.kind) {
            links.push(edge);
        }
    }
    let claims_read = loaded.claims().len();
    // The claims came from this cut or branch and are latest-live (reader R-10).
    let admitted = Admitted::from_cut_claims(adapted, loaded.cut());
    // Containment and membership by SES's own kinds, each membership with
    // its region (reader R-8): no renaming to `place` and `member`.
    let link_kind = |k: &str| format!("{}{k}", claims::LINK_KIND_PREFIX);
    let profile = Profile::higraph()
        .with_containment_kinds(spec.nests.iter().map(|n| link_kind(&n.kind)).collect())
        .with_membership(
            spec.memberships
                .iter()
                .map(|m| (link_kind(&m.kind), Some(m.region)))
                .collect(),
        );
    // SES stores every relationship subject first, whatever it means; the
    // spec says per kind which role is the container (or blob) and which
    // the part (or member), and those win over the stored polarity.
    let mut polarity = Vec::new();
    for n in &spec.nests {
        polarity.push((link_kind(&n.kind), n.container.clone(), Polarity::Tail));
        polarity.push((link_kind(&n.kind), n.part.clone(), Polarity::Head));
    }
    for m in &spec.memberships {
        polarity.push((link_kind(&m.kind), m.blob.clone(), Polarity::Tail));
        polarity.push((link_kind(&m.kind), m.member.clone(), Polarity::Head));
    }
    let mut profile = profile.with_orient_by_role(true).with_role_polarity_by_kind(polarity);
    profile.edge = Selector::False;
    let member_kinds: HashSet<String> =
        spec.memberships.iter().map(|m| link_kind(&m.kind)).collect();
    let sealed = Higraph::read(&admitted, &profile);
    let h = sealed.value();

    let node = |id: NodeId| NodeRef::new(space_of.get(&id.raw()).copied().unwrap_or(0), id.raw());
    let nodes = |ids: Vec<NodeId>| {
        let mut v: Vec<NodeRef> = ids.into_iter().map(node).collect();
        v.sort();
        v
    };
    let forest = h.forest();
    let mut view = HigraphView {
        claims_read,
        ..Default::default()
    };
    for id in forest.node_ids() {
        let kids = forest.children_of(id);
        if !kids.is_empty() {
            view.children.insert(node(id), nodes(kids));
        }
        let parents = forest.parent_candidates(id);
        if parents.len() == 1 {
            view.parent.insert(node(id), node(parents[0]));
        }
    }
    let report = forest.report();
    view.roots = nodes(report.roots.clone());
    let blobs: std::collections::BTreeSet<NodeId> = admitted
        .iter()
        .filter(|c| member_kinds.contains(c.kind().as_str()))
        .filter_map(|c| c.endpoints().first().map(|e| e.node()))
        .collect();
    for blob in blobs {
        view.enclosure.insert(node(blob), nodes(h.enclosed(blob)));
    }
    let regions: BTreeMap<u64, Vec<NodeRef>> = h
        .regions()
        .into_iter()
        .map(|(r, ids)| (r, nodes(ids)))
        .collect();
    view.regions = regions;
    links.sort_by_key(|e| e.id);
    view.links = links;
    let enc = h.enclosure_report();
    view.report = HigraphReport {
        unresolved: nodes(report.unresolved.iter().map(|u| u.node).collect()),
        cycles: report.cycles.iter().map(|c| nodes(c.clone())).collect(),
        enclosure_cycles: enc.cycles.iter().map(|c| nodes(c.clone())).collect(),
        multiply_assigned: nodes(h.region_report().multiply_assigned),
        unoriented: unoriented + enc.unoriented.len(),
    };
    // A sanity check that the forest agrees with the parent map we built.
    debug_assert!(view.parent.keys().all(|n| matches!(
        forest.parent_of(NodeId::from_raw(n.id)),
        infinite_db_reader::mono::Resolved::Known(Some(_))
    )));
    Ok(view)
}

