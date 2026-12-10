use std::collections::{BTreeMap, BTreeSet, HashMap};

use ses_ports::lens::HigraphView;
use ses_ports::{Edge, EdgeId, Endpoint, NodeRef};

use crate::{AxisMap, AxisValue, GraphScene, Input, LinkDecl, NodeInfo, Tone, build};

fn n(id: u128) -> NodeRef {
    NodeRef::new(1, id)
}

fn edge(id: u128, kind: &str, ends: &[(&str, NodeRef)]) -> Edge {
    Edge {
        id: EdgeId(id),
        kind: kind.into(),
        endpoints: ends.iter().map(|(r, n)| Endpoint::new(*r, *n)).collect(),
        attrs: BTreeMap::new(),
    }
}

/// A small three-suite graph:
///
/// * a system S (suite "a") holding P and Q; Q holds R;
/// * a check C (suite "b") linked to Q by `t.of`;
/// * a task T (suite "c") linked to S by `t.about`;
/// * a three-ended link H over P, Q and C;
/// * a blob B enclosing P and Q, P in region 1, Q in region 2.
struct World {
    view: HigraphView,
    nodes: BTreeMap<NodeRef, NodeInfo>,
    links: Vec<LinkDecl>,
}

const S: u128 = 1;
const P: u128 = 2;
const Q: u128 = 3;
const R: u128 = 4;
const C: u128 = 5;
const T: u128 = 6;
const B: u128 = 7;

fn world() -> World {
    let mut view = HigraphView::default();
    let mut parent = HashMap::new();
    parent.insert(n(P), n(S));
    parent.insert(n(Q), n(S));
    parent.insert(n(R), n(Q));
    view.parent = parent;
    view.children.insert(n(S), vec![n(P), n(Q)]);
    view.children.insert(n(Q), vec![n(R)]);
    view.roots = vec![n(S), n(C), n(T)];
    view.enclosure.insert(n(B), vec![n(P), n(Q), n(R)]);
    view.regions.insert(1, vec![n(P)]);
    view.regions.insert(2, vec![n(Q)]);
    view.links = vec![
        edge(10, "t.of", &[("calc", n(C)), ("thing", n(Q))]),
        edge(11, "t.about", &[("task", n(T)), ("thing", n(S))]),
        edge(12, "t.hub", &[("a", n(P)), ("b", n(Q)), ("c", n(C))]),
        edge(13, "t.inside", &[("a", n(R)), ("b", n(Q))]),
    ];
    let mut nodes = BTreeMap::new();
    let wave = |w: i64| AxisValue::rank(w, format!("wave {w}"));
    nodes.insert(n(S), NodeInfo::new("System", "a").axis("flow", wave(0)));
    nodes.insert(n(P), NodeInfo::new("P", "a").axis("flow", wave(1)));
    nodes.insert(
        n(Q),
        NodeInfo::new("Q", "a")
            .axis("flow", wave(0))
            .port("thing", "Checked by", false),
    );
    nodes.insert(n(R), NodeInfo::new("R", "a"));
    nodes.insert(
        n(C),
        NodeInfo::new("Check", "b")
            .axis("flow", wave(2))
            .badge("0.82", Tone::Good)
            .port("calc", "Of", true),
    );
    nodes.insert(n(T), NodeInfo::new("Task", "c").axis("flow", wave(1)));
    nodes.insert(n(B), NodeInfo::new("Blob", "a"));
    World {
        view,
        nodes,
        links: vec![
            LinkDecl::new("t.of", "b", "Checks", "calc", "thing"),
            LinkDecl::new("t.about", "c", "About", "task", "thing"),
        ],
    }
}

fn scene(
    w: &World,
    axes: &AxisMap,
    open: &[u128],
    pins: &[(u128, [f64; 2])],
    scope: Option<u128>,
) -> GraphScene {
    let open: BTreeSet<NodeRef> = open.iter().map(|i| n(*i)).collect();
    let pins: BTreeMap<NodeRef, [f64; 2]> = pins.iter().map(|(i, p)| (n(*i), *p)).collect();
    build(&Input {
        view: &w.view,
        nodes: &w.nodes,
        links: &w.links,
        scope: scope.map(n),
        axes,
        pins: &pins,
        open: &open,
    })
}

#[test]
fn the_same_lens_gives_the_same_picture() {
    let w = world();
    let axes = AxisMap::xy("flow", "suite");
    let a = scene(&w, &axes, &[S, Q], &[], None);
    let b = scene(&w, &axes, &[S, Q], &[], None);
    assert_eq!(a, b);
    assert!(a.flags.is_empty(), "{:?}", a.flags);
}

#[test]
fn columns_follow_the_x_axis_and_order_follows_y() {
    let w = world();
    let s = scene(&w, &AxisMap::xy("flow", "suite"), &[], &[], None);
    let x = |id| s.card(&n(id)).unwrap().rect.x;
    // System is wave 0, Task wave 1, Check wave 2.
    assert!(x(S) < x(T) && x(T) < x(C), "{} {} {}", x(S), x(T), x(C));
    let labels: Vec<&str> = s.columns.iter().map(|c| c.1.as_str()).collect();
    assert_eq!(labels, ["wave 0", "wave 1", "wave 2"]);
}

#[test]
fn a_closed_card_holds_its_children_and_their_links() {
    let w = world();
    let s = scene(&w, &AxisMap::default(), &[], &[], None);
    let sys = s.card(&n(S)).unwrap();
    assert!(sys.container && !sys.open);
    assert_eq!(sys.hidden_children, 2);
    assert!(s.card(&n(Q)).is_none());
    // The check's link to Q lands on the closed system card, naming Q.
    let wire = s.wires.iter().find(|w| w.kind == "t.of").unwrap();
    assert_eq!(wire.from.card, n(C));
    assert_eq!(wire.to.card, n(S));
    assert_eq!(wire.to.node, n(Q));
    assert!(wire.directed);
    // R to Q is inside the closed system: counted, not drawn.
    assert_eq!(sys.inner_links, 1);
}

#[test]
fn an_open_card_draws_children_inside_it_and_wires_reach_ports() {
    let w = world();
    let s = scene(&w, &AxisMap::default(), &[S, Q], &[], None);
    let sys = s.card(&n(S)).unwrap().rect;
    for id in [P, Q, R] {
        let r = s.card(&n(id)).unwrap().rect;
        assert!(
            r.x >= sys.x
                && r.y >= sys.y
                && r.x + r.w <= sys.x + sys.w
                && r.y + r.h <= sys.y + sys.h,
            "{id} outside its container"
        );
    }
    assert_eq!(s.card(&n(R)).unwrap().depth, 2);
    let wire = s.wires.iter().find(|w| w.kind == "t.of").unwrap();
    assert_eq!(wire.to.card, n(Q));
    assert_eq!(wire.to.port.as_deref(), Some("thing"));
    assert_eq!(wire.from.port.as_deref(), Some("calc"));
}

#[test]
fn a_pin_moves_one_card_only() {
    let w = world();
    let axes = AxisMap::xy("flow", "suite");
    let before = scene(&w, &axes, &[], &[], None);
    let after = scene(&w, &axes, &[], &[(T, [900.0, 700.0])], None);
    for card in &before.cards {
        let moved = after.card(&card.node).unwrap();
        if card.node == n(T) {
            assert_eq!([moved.rect.x, moved.rect.y], [900.0, 700.0]);
            assert!(moved.pinned);
        } else {
            assert_eq!(moved.rect, card.rect, "{} moved", card.title);
        }
    }
}

#[test]
fn a_node_in_two_containers_is_drawn_once_and_flagged() {
    let mut w = world();
    let x = n(99);
    w.view.report.unresolved = vec![x];
    let s = scene(&w, &AxisMap::default(), &[S], &[], None);
    assert_eq!(s.cards.iter().filter(|c| c.node == x).count(), 1);
    assert!(s.flags.iter().any(|f| f.node == Some(x)));
    // Nobody described it: it is drawn plainly, never hidden.
    assert_eq!(s.card(&x).unwrap().title, x.to_string());
}

#[test]
fn a_link_out_of_the_scope_is_a_portal() {
    let w = world();
    let s = scene(&w, &AxisMap::default(), &[Q], &[], Some(S));
    assert!(s.card(&n(C)).is_none());
    let portal = s.portals.iter().find(|p| p.kind == "t.of").unwrap();
    assert_eq!(portal.card, n(Q));
    assert_eq!(portal.target, n(C));
    assert_eq!(portal.target_title, "Check");
    assert!(!portal.outward);
    assert_eq!(portal.port.as_deref(), Some("thing"));
}

#[test]
fn three_ends_make_a_hub() {
    let w = world();
    let s = scene(&w, &AxisMap::default(), &[S], &[], None);
    let hub = s.hubs.iter().find(|h| h.kind == "t.hub").unwrap();
    assert_eq!(hub.spokes.len(), 3);
    assert!(hub.away.is_empty());
    let inside = scene(&w, &AxisMap::default(), &[], &[], Some(S));
    let hub = inside.hubs.iter().find(|h| h.kind == "t.hub").unwrap();
    assert_eq!(hub.spokes.len(), 2);
    assert_eq!(hub.away, vec![("c".to_string(), n(C))]);
}

#[test]
fn planes_by_suite_and_threads_between_them() {
    let w = world();
    let axes = AxisMap::xy("flow", "suite").with_plane("suite");
    let s = scene(&w, &axes, &[], &[], None);
    let labels: Vec<&str> = s.planes.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["a", "b", "c"]);
    assert!(s.planes[1].z > s.planes[0].z);
    assert_eq!(s.card(&n(C)).unwrap().plane, 1);
    let wire = s.wires.iter().find(|w| w.kind == "t.of").unwrap();
    assert!(wire.across);
}

#[test]
fn a_slice_fades_what_is_off_it() {
    let w = world();
    let axes = AxisMap::xy("flow", "suite").sliced("suite", AxisValue::category("a"));
    let s = scene(&w, &axes, &[], &[], None);
    assert!(!s.card(&n(S)).unwrap().out_of_slice);
    assert!(s.card(&n(C)).unwrap().out_of_slice);
    assert!(s.card(&n(T)).unwrap().out_of_slice);
}

#[test]
fn a_blob_wraps_its_members_with_their_regions() {
    let w = world();
    let s = scene(&w, &AxisMap::default(), &[S], &[], None);
    let blob = s.blobs.iter().find(|b| b.blob == n(B)).unwrap();
    assert_eq!(blob.title, "Blob");
    let members: Vec<(NodeRef, Option<u64>)> =
        blob.members.iter().map(|m| (m.card, m.region)).collect();
    // R is inside the closed Q, so Q stands for it once.
    assert_eq!(members, vec![(n(P), Some(1)), (n(Q), Some(2))]);
    // Closed system: both members collapse onto it.
    let s = scene(&w, &AxisMap::default(), &[], &[], None);
    let blob = s.blobs.iter().find(|b| b.blob == n(B)).unwrap();
    assert_eq!(blob.members.len(), 1);
    assert_eq!(blob.members[0].card, n(S));
}

mod hub {
    use std::sync::Arc;

    use ses_ports::describe::{GraphPart, GraphSource};
    use ses_ports::{Principal, Role, SesError, SesResult};

    use super::{edge, n};
    use crate::{AxisMap, GraphHub, LinkDecl, NodeInfo, SceneRequest};

    struct Fake(&'static str, Option<GraphPart>);

    impl GraphSource for Fake {
        fn suite(&self) -> &'static str {
            self.0
        }
        fn link_kinds(&self) -> Vec<LinkDecl> {
            vec![LinkDecl::new("a.b", self.0, "AB", "from", "to")]
        }
        fn part(&self, _: &Principal, _: ses_ports::NodeRef) -> SesResult<GraphPart> {
            self.1
                .clone()
                .ok_or_else(|| SesError::Internal("down".into()))
        }
        fn follow(&self, _: ses_ports::NodeRef, _: &GraphPart) -> Vec<String> {
            vec![format!("{}/k", self.0)]
        }
    }

    fn who() -> Principal {
        Principal {
            person: n(99),
            name: "A".into(),
            email: "a@example.com".into(),
            roles: vec![Role::Admin],
        }
    }

    #[test]
    fn the_hub_draws_every_source_it_can_and_names_the_rest() {
        let mut one = GraphPart::default();
        one.nodes.insert(n(1), NodeInfo::new("One", "left"));
        let mut two = GraphPart::default();
        two.nodes.insert(n(2), NodeInfo::new("Two", "right"));
        two.links
            .push(edge(5, "a.b", &[("from", n(2)), ("to", n(1))]));
        let hub = GraphHub::new()
            .with(Arc::new(Fake("left", Some(one))))
            .with(Arc::new(Fake("right", Some(two))))
            .with(Arc::new(Fake("broken", None)));
        let req = SceneRequest {
            axes: AxisMap::xy("suite", "suite").with_plane("suite"),
            ..SceneRequest::default()
        };
        let reply = hub.scene(&who(), n(50), &req).unwrap();
        assert_eq!(reply.scene.cards.len(), 2);
        assert_eq!(reply.scene.wires.len(), 1);
        assert!(reply.scene.wires[0].across);
        assert_eq!(reply.follow, ["left/k", "right/k"]);
        assert_eq!(reply.missing.len(), 1);
        assert_eq!(reply.axes[0].id, "suite");
        assert_eq!(reply.links.len(), 3);

        let hidden = SceneRequest {
            hide: ["right".to_string()].into(),
            ..req.clone()
        };
        let reply = hub.scene(&who(), n(50), &hidden).unwrap();
        assert_eq!(reply.scene.cards.len(), 1);
        let json = serde_json::to_string(&reply).unwrap();
        assert!(json.contains("\"One\""));

        let only_broken = SceneRequest {
            hide: ["left".to_string(), "right".to_string()].into(),
            ..req
        };
        assert!(hub.scene(&who(), n(50), &only_broken).is_err());
    }
}
