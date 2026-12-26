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

    #[test]
    fn a_source_beside_the_pages_is_told_of_and_not_drawn() {
        let mut one = GraphPart::default();
        one.nodes.insert(n(1), NodeInfo::new("One", "left"));
        let mut files = GraphPart::default();
        files.nodes.insert(n(2), NodeInfo::new("A file", "files"));
        files.links.push(edge(5, "a.b", &[("from", n(2)), ("to", n(1))]));
        let hub = GraphHub::new()
            .with(Arc::new(Fake("left", Some(one))))
            .with_beside(Arc::new(Fake("files", Some(files.clone()))))
            // Refused to this person: left out, and no reason to fail.
            .with_beside(Arc::new(Fake("billing", None)));
        let near = hub.around(&who(), n(50), n(1)).unwrap();
        assert_eq!(near.links.len(), 1);
        assert_eq!(near.links[0].other.info.as_ref().unwrap().title, "A file");
        let drawn = hub.scene(&who(), n(50), &SceneRequest::default()).unwrap();
        assert_eq!(drawn.scene.cards.len(), 1);
        assert!(drawn.missing.is_empty(), "{:?}", drawn.missing);

        // It never opens a project the editor's own sources refuse.
        let shut = GraphHub::new().with(Arc::new(Fake("left", None))).with_beside(Arc::new(Fake("files", Some(files))));
        assert!(shut.around(&who(), n(50), n(1)).is_err());
        assert!(shut.readable(&who(), n(50)).is_err());
    }

    /// A source that has something inside card 1 (a calc's page).
    struct Deep;

    impl GraphSource for Deep {
        fn suite(&self) -> &'static str {
            "deep"
        }
        fn part(&self, _: &Principal, _: ses_ports::NodeRef) -> SesResult<GraphPart> {
            let mut p = GraphPart::default();
            p.nodes.insert(n(1), NodeInfo::new("Calc", "deep"));
            Ok(p)
        }
        fn inside(&self, _: &Principal, _: ses_ports::NodeRef, node: ses_ports::NodeRef) -> SesResult<Option<GraphPart>> {
            if node == n(3) {
                // A card inside the page opens too (a material).
                let mut p = GraphPart::default();
                p.nodes.insert(n(4), NodeInfo::new("Grade No.2", "deep"));
                p.nests.push((n(4), n(3)));
                return Ok(Some(p));
            }
            if node != n(1) {
                return Ok(None);
            }
            let mut p = GraphPart::default();
            p.nodes.insert(n(2), NodeInfo::new("Pod", "deep"));
            p.nodes.insert(n(3), NodeInfo::new("x = 2", "deep"));
            p.nests.push((n(2), n(1)));
            p.nests.push((n(3), n(2)));
            Ok(Some(p))
        }
    }

    #[test]
    fn the_3d_model_holds_what_the_scene_shows_with_no_layout() {
        let hub = GraphHub::new().with(Arc::new(Deep));
        let req = SceneRequest { scope: Some(n(1)), open: [n(2), n(3)].into(), ..SceneRequest::default() };
        let m = hub.model(&who(), n(50), &req).unwrap();
        assert!(m.problems().is_empty(), "{:?}", m.problems());
        let titles: Vec<_> = m.nodes.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, vec!["Pod", "x = 2", "Grade No.2"], "containers first, all the way in");
        let grade = m.index(&n(4).to_string()).unwrap();
        assert_eq!(m.chain(grade).len(), 3);
        // The model is the same parts the scene draws.
        let scene = hub.scene(&who(), n(50), &req).unwrap().scene;
        for c in &scene.cards {
            assert!(m.index(&c.node.to_string()).is_some(), "{} is in the scene but not the model", c.title);
        }
    }

    #[test]
    fn looking_into_a_card_asks_its_source_what_is_inside() {
        let hub = GraphHub::new().with(Arc::new(Deep));
        let top = hub.scene(&who(), n(50), &SceneRequest::default()).unwrap();
        assert_eq!(top.scene.cards.len(), 1, "only built when asked");
        let inside = SceneRequest { scope: Some(n(1)), ..SceneRequest::default() };
        let reply = hub.scene(&who(), n(50), &inside).unwrap();
        let titles: Vec<_> = reply.scene.cards.iter().map(|c| c.title.as_str()).collect();
        assert!(titles.contains(&"Pod"), "{titles:?}");
        assert!(!titles.contains(&"Grade No.2"), "{titles:?}");
        // Open the page and, inside it, a card of the page.
        let deeper = SceneRequest { scope: Some(n(1)), open: [n(2), n(3)].into(), ..SceneRequest::default() };
        let reply = hub.scene(&who(), n(50), &deeper).unwrap();
        let titles: Vec<_> = reply.scene.cards.iter().map(|c| c.title.as_str()).collect();
        assert!(titles.contains(&"Grade No.2"), "{titles:?}");
    }
}

mod drawing {
    use super::{n, scene, world};
    use crate::AxisMap;
    use crate::draw::{Cut, Eye, draw, palette};

    fn stacked() -> crate::GraphScene {
        let w = world();
        scene(
            &w,
            &AxisMap::xy("flow", "suite").with_plane("suite"),
            &[],
            &[],
            None,
        )
    }

    #[test]
    fn the_eye_maps_both_ways_and_zooms_about_the_pointer() {
        let mut eye = Eye::new([800.0, 600.0]);
        eye.centre = [100.0, 50.0];
        eye.zoom = 2.0;
        for depth in [0.0, 400.0, 800.0] {
            let s = eye.to_screen([130.0, -20.0], depth);
            let back = eye.to_canvas(s, depth);
            assert!((back[0] - 130.0).abs() < 1e-9 && (back[1] + 20.0).abs() < 1e-9);
        }
        assert_eq!(eye.to_screen([100.0, 50.0], 0.0), [400.0, 300.0]);
        let under = eye.to_canvas([200.0, 100.0], 0.0);
        eye.zoom_at([200.0, 100.0], 1.7);
        let still = eye.to_canvas([200.0, 100.0], 0.0);
        assert!((under[0] - still[0]).abs() < 1e-9 && (under[1] - still[1]).abs() < 1e-9);
    }

    #[test]
    fn stacked_planes_draw_sheets_and_threads_flat_draws_one_plane_and_portals() {
        let s = stacked();
        let mut eye = Eye::new([1200.0, 800.0]);
        let all = draw(&s, &eye);
        // One sheet per plane, a card box per card, a thread between planes.
        let sheets = all.back.iter().filter(|b| b.fill == palette::PLANE).count();
        assert_eq!(sheets, s.planes.len());
        assert!(all.segments.iter().any(|g| g.color == palette::THREAD));
        assert_eq!(all.hits.len(), s.cards.len());
        // Deeper planes sit up and to the right.
        let a = eye.to_screen([0.0, 0.0], s.planes[0].z);
        let b = eye.to_screen([0.0, 0.0], s.planes[1].z);
        assert!(b[0] > a[0] && b[1] < a[1]);

        eye.cut = Cut::Flat { plane: 1 };
        let flat = draw(&s, &eye);
        let on_one = s.cards.iter().filter(|c| c.plane == 1).count();
        assert_eq!(flat.hits.len(), on_one);
        assert!(!flat.segments.iter().any(|g| g.color == palette::THREAD));
        // Fitting puts every shown plane on screen.
        eye.cut = Cut::Stacked { tilt: 1.0 };
        eye.fit_scene(&s);
        for p in &s.planes {
            for (x, y) in [
                (p.bounds.x, p.bounds.y),
                (p.bounds.x + p.bounds.w, p.bounds.y + p.bounds.h),
            ] {
                let q = eye.to_screen([x, y], p.z);
                assert!(
                    q[0] >= 0.0 && q[0] <= 1200.0 && q[1] >= 0.0 && q[1] <= 800.0,
                    "{q:?}"
                );
            }
        }
        assert!(flat.overlay.iter().any(|b| b.fill == palette::PORTAL));
    }

    #[test]
    fn small_cards_lose_their_words_first() {
        let s = stacked();
        let mut eye = Eye::new([1200.0, 800.0]);
        eye.zoom = 1.0;
        let near = draw(&s, &eye);
        assert!(near.labels.iter().any(|l| l.text.starts_with("Check")));
        eye.zoom = 0.2;
        let far = draw(&s, &eye);
        assert!(!far.labels.iter().any(|l| l.text.starts_with("Check")));
        // Plane names stay, so a far view still says what is where.
        assert!(far.labels.iter().any(|l| l.text == "b"));
        let _ = n(1);
    }

    #[test]
    fn a_wire_curve_starts_and_ends_on_its_ends() {
        let pts = crate::draw::curve([0.0, 0.0], [200.0, 80.0], 10);
        assert_eq!(pts.first(), Some(&[0.0, 0.0]));
        let last = pts.last().unwrap();
        assert!((last[0] - 200.0).abs() < 1e-9 && (last[1] - 80.0).abs() < 1e-9);
    }
}

mod controls {
    use super::{C, T, n, scene, world};
    use crate::AxisMap;
    use crate::controls::{Controls, Said};
    use crate::draw::Cut;

    fn ready() -> Controls {
        let w = world();
        let s = scene(
            &w,
            &AxisMap::xy("flow", "suite").with_plane("suite"),
            &[],
            &[],
            None,
        );
        let mut c = Controls::new([1200.0, 800.0]);
        c.set_scene(s, true);
        c
    }

    fn centre_of(c: &mut Controls, node: u128) -> [f64; 2] {
        let r = c
            .drawing()
            .hits
            .iter()
            .find(|(k, _)| *k == n(node))
            .unwrap()
            .1;
        [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
    }

    #[test]
    fn click_picks_drag_pans_and_double_click_asks_to_open() {
        let mut c = ready();
        let at = centre_of(&mut c, C);
        c.pointer_down(at, 0);
        assert!(c.pointer_up(at, 0.0));
        assert_eq!(c.picked, Some(n(C)));
        assert_eq!(c.take_said(), [Said::Picked { node: Some(n(C)) }]);
        assert!(
            c.drawing()
                .overlay
                .iter()
                .any(|b| b.stroke == crate::draw::palette::PICKED)
        );

        // Drag from empty space pans; the card moves with the pointer.
        let before = centre_of(&mut c, C);
        c.pointer_down([2.0, 2.0], 0);
        c.pointer_move([52.0, 32.0]);
        c.pointer_up([52.0, 32.0], 100.0);
        let after = centre_of(&mut c, C);
        assert!(
            (after[0] - before[0] - 50.0).abs() < 1e-6,
            "{before:?} {after:?}"
        );
        assert!((after[1] - before[1] - 30.0).abs() < 1e-6);

        // A double-click on a container asks for it to open.
        let s = c.scene.clone().unwrap();
        let container = s.cards.iter().find(|k| k.container).unwrap().node;
        let r = c
            .drawing()
            .hits
            .iter()
            .find(|(k, _)| *k == container)
            .unwrap()
            .1;
        let at = [r[0] + 5.0, r[1] + 5.0];
        c.take_said();
        for t in [1000.0, 1200.0] {
            c.pointer_down(at, 0);
            c.pointer_up(at, t);
        }
        assert!(c.take_said().contains(&Said::Toggle { node: container }));
    }

    #[test]
    fn dragging_from_one_card_to_another_proposes_a_wire() {
        let mut c = ready();
        let (a, b) = (centre_of(&mut c, C), centre_of(&mut c, T));
        c.pointer_down(a, 0);
        assert!(c.pointer_move([a[0] + 30.0, a[1] + 10.0]));
        assert!(
            c.drawing()
                .segments
                .iter()
                .any(|s| s.color == crate::draw::palette::PICKED)
        );
        c.pointer_move(b);
        assert!(c.pointer_up(b, 0.0));
        assert_eq!(
            c.take_said(),
            [Said::Wire {
                from: n(C),
                to: n(T)
            }]
        );
        assert!(
            !c.drawing()
                .segments
                .iter()
                .any(|s| s.color == crate::draw::palette::PICKED)
        );
        // Let go over empty space: nothing is proposed.
        c.pointer_down(a, 0);
        c.pointer_move([a[0] + 30.0, a[1] + 10.0]);
        c.pointer_up([1.0, 1.0], 10.0);
        assert!(c.take_said().is_empty());
    }

    #[test]
    fn keys_switch_the_cut_and_walk_the_planes() {
        let mut c = ready();
        assert!(c.key("s"));
        assert_eq!(c.eye.cut, Cut::Flat { plane: 0 });
        assert!(c.key("]"));
        assert_eq!(c.eye.cut, Cut::Flat { plane: 1 });
        assert!(c.key("["));
        assert!(c.key("["));
        assert_eq!(c.eye.cut, Cut::Flat { plane: 2 });
        assert!(c.key("S"));
        assert!(matches!(c.eye.cut, Cut::Stacked { .. }));
        assert!(!c.key("q"));
    }
}

mod saved_views {
    use ses_graph::GraphDb;
    use ses_ports::{Graph, Op, SesError, spaces};

    use crate::draw::Cut;
    use crate::views::{SavedView, delete, list, save};
    use crate::{AxisMap, AxisValue, SceneRequest};

    #[test]
    fn a_view_saves_reads_back_refuses_stale_copies_and_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let graph = GraphDb::open(dir.path()).unwrap();
        graph
            .declare(&[spaces::PROJECT, spaces::GRAPH_VIEW])
            .unwrap();
        let project = graph.alloc_node(spaces::PROJECT).unwrap();
        graph
            .apply(vec![Op::Put {
                node: project,
                payload: b"{}".to_vec(),
                tags: vec![],
            }])
            .unwrap();
        let mut request = SceneRequest {
            axes: AxisMap::xy("schedule", "task_status")
                .with_plane("suite")
                .sliced("check_status", AxisValue::rank(0, "Fails")),
            ..SceneRequest::default()
        };
        request.open.insert(super::n(3));
        request.pins.insert(super::n(4), [12.5, -3.0]);
        request.hide.insert("billing".into());
        let new = SavedView {
            id: None,
            name: " Schedule across suites ".into(),
            request: request.clone(),
            cut: Cut::Flat { plane: 2 },
            version: 0,
            look: Some(crate::views::Look3d {
                pins: [("ab".to_string(), [1.0, 2.0, 3.0])].into(),
                folded: vec!["cd".into()],
                eye: [0.0, -9000.0, 12000.0],
                target: [10.0, 20.0, 0.0],
            }),
        };
        let saved = save(&graph, project, &new).unwrap();
        assert_eq!(saved.name, "Schedule across suites");
        assert_eq!(saved.request, request);
        assert_eq!(saved.look, new.look);
        assert_eq!(list(&graph, project).unwrap(), vec![saved.clone()]);
        // A second view with the same name is refused.
        assert!(save(&graph, project, &new).is_err());
        // Edit from the saved copy; then the old copy is stale.
        let mut edit = saved.clone();
        edit.cut = Cut::Stacked { tilt: 0.5 };
        let edited = save(&graph, project, &edit).unwrap();
        assert!(edited.version > saved.version);
        assert!(matches!(
            save(&graph, project, &saved),
            Err(SesError::Conflict(_))
        ));
        delete(&graph, project, edited.id.unwrap()).unwrap();
        assert!(list(&graph, project).unwrap().is_empty());
    }
}

/// What a right click on a node shows: its container, what it holds, and
/// each link read from its own side, across suites.
#[test]
fn around_reads_each_link_from_the_nodes_side() {
    use ses_ports::describe::GraphPart;
    let decls = vec![
        LinkDecl::new("rel.bears_on", "drafting", "Bears on", "thing", "to"),
        LinkDecl::new("check.of", "analysis", "Checks", "check", "thing"),
        LinkDecl::new("flow.*", "drafting", "Flow", "from", "to"),
    ];
    let mut d = GraphPart::default();
    for (id, t) in [(1, "Whole"), (2, "Middle"), (3, "Base"), (4, "Top")] {
        d.nodes.insert(n(id), NodeInfo::new(t, "drafting"));
    }
    for c in [2, 3, 4] {
        d.nests.push((n(c), n(1)));
    }
    d.links.push(edge(10, "rel.bears_on", &[("thing", n(2)), ("to", n(3))]));
    d.links.push(edge(11, "rel.bears_on", &[("thing", n(4)), ("to", n(2))]));
    d.links.push(edge(12, "flow.gravity", &[("from", n(4)), ("to", n(2))]));
    let mut a = GraphPart::default();
    a.nodes.insert(
        n(20),
        NodeInfo::new("Middle check", "analysis").opens_at("/projects/p/engineering/runs/20"),
    );
    a.links.push(edge(13, "check.of", &[("check", n(20)), ("thing", n(2))]));
    // A link that does not touch the middle is not its business.
    a.links.push(edge(14, "check.of", &[("check", n(20)), ("thing", n(3))]));

    let parts = [d, a];
    let out = crate::around(&parts, &decls, n(2));
    assert_eq!(out.info.as_ref().unwrap().title, "Middle");
    assert_eq!(out.within.len(), 1);
    assert_eq!(out.within[0].node, n(1));
    assert!(out.holds.is_empty());
    let read: Vec<(bool, &str, String)> = out
        .links
        .iter()
        .map(|l| {
            (
                l.outgoing,
                l.label.as_str(),
                l.other.info.as_ref().unwrap().title.clone(),
            )
        })
        .collect();
    assert_eq!(
        read,
        vec![
            (true, "Bears on", "Base".to_string()),
            (false, "Bears on", "Top".to_string()),
            (false, "Checks", "Middle check".to_string()),
            (false, "Gravity", "Top".to_string()),
        ]
    );
    let check = out.links.iter().find(|l| l.kind == "check.of").unwrap();
    assert_eq!(
        check.other.info.as_ref().unwrap().open.as_deref(),
        Some("/projects/p/engineering/runs/20")
    );
    // The whole holds three things, and sits in nothing.
    let b = crate::around(&parts, &decls, n(1));
    assert_eq!(b.holds.len(), 3);
    assert!(b.within.is_empty());
}
