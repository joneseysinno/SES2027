//! [`ses_ports::lens`] on infinite-db-reader 0.1.1.
//!
//! The reader loads only the spec's spaces and the relationships whose
//! every end stays inside them (`EndScopeSource`), at a sealed cut. Nest and
//! membership kinds are named to the reader's profile as SES's own kinds,
//! each membership with its region. SES writes a relationship subject first
//! (first end = tail), whatever it means, so each nest or membership claim
//! is turned to container-tail, part-head by the spec's roles before the
//! reader sees it (see `reoriented`, feedback R-11). The reader then does
//! the structural work: parents and their conflicts, cycles, enclosure
//! through nesting and membership, regions. Nothing is written back.

use std::collections::{BTreeMap, HashMap, HashSet};

use infinite_db::claim::Endpoint as ClaimEnd;
use infinite_db::kind::{Directionality, Polarity, Role};
use infinite_db::tags::TagSet;
use infinite_db::{Claim, NodeId, SpaceId};
use infinite_db_reader::cap::{Containment, Enclosure, Regions};
use infinite_db_reader::family::higraph::Higraph;
use infinite_db_reader::source::{Admitted, EndScopeSource};
use infinite_db_reader::{Profile, Selector};
use ses_ports::lens::{HigraphReport, HigraphSpec, HigraphView};
use ses_ports::{GraphError, GraphResult, NodeRef};

use crate::GraphDb;
use crate::claims::{self, TAG_SPACE};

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
        cut: cut.clone(),
        node_scopes: spec.spaces.iter().map(|s| SpaceId(*s as u64)).collect(),
    }
    .load(&db.db)
    .map_err(|e| GraphError::Storage(e.to_string()))?;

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
        let oriented =
            |tail_role: &str, head_role: &str| Some((edge.role(tail_role)?, edge.role(head_role)?));
        if let Some(n) = spec.nests.iter().find(|n| n.kind == edge.kind) {
            match oriented(&n.container, &n.part) {
                Some((c, p)) => adapted.push(reoriented(claim, c, p)),
                None => unoriented += 1,
            }
        } else if let Some(m) = spec.memberships.iter().find(|m| m.kind == edge.kind) {
            match oriented(&m.blob, &m.member) {
                Some((b, p)) => adapted.push(reoriented(claim, b, p)),
                None => unoriented += 1,
            }
        } else if spec.links.contains(&edge.kind) {
            links.push(edge);
        }
    }
    let claims_read = loaded.claims().len();
    // The claims came from this cut and are latest-live (reader R-10).
    let admitted = Admitted::from_cut_claims(adapted, &cut);
    // Containment and membership by SES's own kinds, each membership with
    // its region (reader R-8): no renaming to `place` and `member`.
    let link_kind = |k: &str| format!("{}{k}", claims::LINK_KIND_PREFIX);
    let mut profile = Profile::higraph()
        .with_containment_kinds(spec.nests.iter().map(|n| link_kind(&n.kind)).collect())
        .with_membership(
            spec.memberships
                .iter()
                .map(|m| (link_kind(&m.kind), Some(m.region)))
                .collect(),
        );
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

/// The same claim (id, session, revision and kind, so the cut still admits
/// it) with two ends: `tail` is the container or blob. The reader's role
/// map is one map for every kind, and SES names roles per kind (`edition`
/// is a blob of its symbols and a member of a bundle), so orientation stays
/// here until the reader can orient by (kind, role): feedback R-11.
fn reoriented(claim: &Claim, tail: NodeRef, head: NodeRef) -> Claim {
    let end = |role: &str, n: NodeRef, polarity| {
        let mut tags = TagSet::new();
        tags.insert(TAG_SPACE, n.space as u64);
        ClaimEnd::new(Role::new(role), NodeId::from_raw(n.id))
            .with_polarity(polarity)
            .with_tags(tags)
    };
    Claim::new(claim.id(), claim.revision(), claim.scope(), claim.kind().clone())
        .with_session(claim.session())
        .with_directionality(Directionality::Directed)
        .with_endpoints(vec![
            end("container", tail, Polarity::Tail),
            end("part", head, Polarity::Head),
        ])
}
