//! [`ses_ports::lens`] on infinite-db-reader.
//!
//! SES writes a relationship subject first (first end = tail), whatever it
//! means. The reader's place forest and higraph want a container at the
//! tail and a part at the head, under one containment kind and one
//! membership kind. So the spec's named kinds are re-read here into the
//! reader's vocabulary (`place`, `member`, links), oriented by role, then
//! the reader does the structural work at a sealed cut: parents and their
//! conflicts, cycles, enclosure through nesting and membership, regions.
//! Nothing is written back. The re-read is logged as feedback (R-7, R-8).

use std::collections::{BTreeMap, HashMap, HashSet};

use infinite_db::claim::Endpoint as ClaimEnd;
use infinite_db::kind::{Directionality, Polarity, Role};
use infinite_db::tags::TagSet;
use infinite_db::{Claim, Kind, NodeId, SpaceId};
use infinite_db_reader::cap::{Containment, Enclosure, Regions};
use infinite_db_reader::family::higraph::Higraph;
use infinite_db_reader::source::{CutSource, admit};
use infinite_db_reader::{Profile, Selector};
use ses_ports::lens::{HigraphReport, HigraphSpec, HigraphView};
use ses_ports::{GraphError, GraphResult, NodeRef};

use crate::GraphDb;
use crate::claims::{self, TAG_SPACE};

const PLACE: &str = "place";
const MEMBER: &str = "member";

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
    let mut scopes: Vec<SpaceId> = spec.spaces.iter().map(|s| SpaceId(*s as u64)).collect();
    scopes.push(claims::link_scope());
    let loaded = CutSource {
        cut: cut.clone(),
        scopes: Some(scopes),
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
                Some((c, p)) => adapted.push(reoriented(claim, PLACE, c, p, None)),
                None => unoriented += 1,
            }
        } else if let Some(m) = spec.memberships.iter().find(|m| m.kind == edge.kind) {
            match oriented(&m.blob, &m.member) {
                Some((b, p)) => adapted.push(reoriented(claim, MEMBER, b, p, Some(m.region))),
                None => unoriented += 1,
            }
        } else if spec.links.contains(&edge.kind) {
            links.push(edge);
        }
    }
    let claims_read = loaded.claims().len();
    let admitted = admit(&adapted, &cut);
    let mut profile = Profile::higraph();
    profile.edge = Selector::False;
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
    let blobs: std::collections::BTreeSet<NodeId> = adapted
        .iter()
        .filter(|c| c.kind().as_str() == MEMBER)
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

/// The same claim (id, session, revision, so the cut still admits it) in the
/// reader's vocabulary: `tail` is the container or blob.
fn reoriented(
    claim: &Claim,
    kind: &str,
    tail: NodeRef,
    head: NodeRef,
    region: Option<u64>,
) -> Claim {
    let end = |role: &str, n: NodeRef, polarity| {
        let mut tags = TagSet::new();
        tags.insert(TAG_SPACE, n.space as u64);
        ClaimEnd::new(Role::new(role), NodeId::from_raw(n.id))
            .with_polarity(polarity)
            .with_tags(tags)
    };
    let mut tags = TagSet::new();
    if let Some(r) = region {
        tags.insert(Profile::higraph().region_tag, r);
    }
    Claim::new(claim.id(), claim.revision(), claim.scope(), Kind::new(kind))
        .with_session(claim.session())
        .with_directionality(Directionality::Directed)
        .with_endpoints(vec![
            end("container", tail, Polarity::Tail),
            end("part", head, Polarity::Head),
        ])
        .with_tags(tags)
}
