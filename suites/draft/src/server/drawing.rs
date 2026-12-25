//! Drawings made by pulling (`ses_draw`, ADR 0128).
//!
//! A drawing is one node; each piece is its own small node. What a piece
//! sits on is a relationship (`draft.on_face`), not a field, so the graph
//! can answer "what sits on this column" and another suite can read the
//! same pieces. The same edge says what keeps the piece there, each way
//! along that face (ADR 0137). What its end runs up to (ADR 0140), a joint's
//! other face and the detail it is made to (ADR 0134) are relationships too, and so is what it
//! lines up with. A row, or pieces of one length, is one edge with them all.
//! A kept view is a node too, with an edge to what it is held to (ADR 0145).
//! Nothing stores where a piece is in space. A save writes
//! only the pieces that changed.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_draw::{Common, Detail, Drawing, FaceId, Holds, Keep, Kept, On, Part, Piece, Set, View};
use ses_units::Length;
use ses_ports::{EdgeId, Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces};

use super::DraftService;
use super::store::{self, Ref, Stored, r};
use crate::dto::*;
use crate::kinds;

#[derive(Serialize, Deserialize, Clone)]
struct DrawingRec {
    project: NodeRef,
    name: String,
    revision: u32,
    /// The one drawn in the project's model, with its walls and floors.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    model: bool,
    /// The pieces of the model it was brought in as (ADR 0196).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    into: Vec<NodeRef>,
    #[serde(default)]
    updated_by: Option<NodeRef>,
    updated_at: i64,
}

/// A detail its joints are made to.
#[derive(Serialize, Deserialize, Clone)]
struct DetailRec {
    drawing: NodeRef,
    #[serde(flatten)]
    detail: Detail,
}

/// A kept view without what it is held to (that is an edge).
#[derive(Serialize, Deserialize, Clone)]
struct ViewRec {
    drawing: NodeRef,
    #[serde(flatten)]
    view: View,
}

/// A piece without the faces it is on and joins (those are edges).
#[derive(Serialize, Deserialize, Clone)]
struct PieceRec {
    drawing: NodeRef,
    #[serde(flatten)]
    piece: Piece,
}

const PULLED_FOR: Ref = r("project", kinds::PULLED_FOR, "drawing", "project", false);
const PIECE_OF: Ref = r("drawing", kinds::PIECE_OF, "piece", "drawing", false);

const DETAIL_OF: Ref = r("drawing", kinds::DETAIL_OF, "detail", "drawing", false);

const VIEW_OF: Ref = r("drawing", kinds::VIEW_OF, "view", "drawing", false);

impl Stored for ViewRec {
    const SPACE: ses_ports::SpaceDecl = spaces::PULL_VIEW;
    const REFS: &'static [Ref] = &[VIEW_OF];
}
impl Stored for DetailRec {
    const SPACE: ses_ports::SpaceDecl = spaces::PULL_DETAIL;
    const REFS: &'static [Ref] = &[DETAIL_OF];
}
impl Stored for DrawingRec {
    const SPACE: ses_ports::SpaceDecl = spaces::PULL_DRAWING;
    const REFS: &'static [Ref] = &[PULLED_FOR, store::UPDATED_BY];
}
impl Stored for PieceRec {
    const SPACE: ses_ports::SpaceDecl = spaces::PULL_PIECE;
    const REFS: &'static [Ref] = &[PIECE_OF];
}

/// A piece pulled in the project's model, as systems and assemblies see it.
pub(super) struct PulledPiece {
    pub node: NodeRef,
    /// `piece-4`, as the scene calls it.
    pub key: String,
    pub name: String,
    /// What it sits on: a thing of the model or another piece.
    pub on: Option<String>,
}

/// What is pulled in the project's model, except the pieces that only stand
/// for a wall or a floor something was drawn on.
pub(super) fn pulled_pieces(graph: &dyn ses_ports::Graph, project: NodeRef) -> SesResult<Vec<PulledPiece>> {
    let Some((id, _)) = store::under::<DrawingRec>(graph, project, &PULLED_FOR)?.into_iter().find(|(_, r)| r.model) else {
        return Ok(Vec::new());
    };
    let recs = store::under::<PieceRec>(graph, id, &PIECE_OF)?;
    let key = |p: &Piece| p.thing().map_or_else(|| ses_draw::drawing::key(p.id), String::from);
    let keys: BTreeMap<NodeRef, String> = recs.iter().map(|(n, r)| (*n, key(&r.piece))).collect();
    let mut out = Vec::new();
    for (node, r) in recs.iter().filter(|(_, r)| r.piece.thing().is_none()) {
        let on = graph.edges_at(node, Some(kinds::ON_FACE))?.iter().find(|e| e.role("piece") == Some(*node)).and_then(|e| e.role("on"));
        out.push(PulledPiece { node: *node, key: key(&r.piece), name: r.piece.name(), on: on.and_then(|n| keys.get(&n).cloned()) });
    }
    out.sort_by(|a, b| (a.key.len(), &a.key).cmp(&(b.key.len(), &b.key)));
    Ok(out)
}

/// A piece that was deleted, and what it was in. The window's own undo saves
/// it again as a new node, and it goes back where it was.
pub(super) struct Gone {
    piece: Piece,
    was_in: Vec<(&'static str, &'static str, NodeRef)>,
}

/// What a piece can be in: the edge and the role at its other end.
const IN: [(&str, &str); 2] = [(kinds::IN_SYSTEM, "system"), (kinds::IN_ASSEMBLY, "assembly")];

fn face_name(f: FaceId) -> String {
    match f {
        FaceId::Start => "start".into(),
        FaceId::End => "end".into(),
        FaceId::Side(i) => format!("side-{i}"),
    }
}

fn face_from(s: &str) -> Option<FaceId> {
    match s {
        "start" => Some(FaceId::Start),
        "end" => Some(FaceId::End),
        _ => s.strip_prefix("side-")?.parse().ok().map(FaceId::Side),
    }
}

/// One of a piece's own relationships: its kind, the other end's role and
/// node, and the face there.
#[derive(Clone, PartialEq)]
struct Tie {
    kind: &'static str,
    role: &'static str,
    to: NodeRef,
    face: Option<String>,
    /// What keeps the piece there, each way along the face ([`WAYS`]).
    kept: Kept,
    /// Which way it lines up with another piece, and by what.
    line: Option<(usize, Part, Part, Length)>,
}

/// The attributes that hold it.
const WAYS: [&str; 2] = ["across", "along"];

impl Tie {
    fn edge(&self, piece: NodeRef) -> NewEdge {
        let e = NewEdge::new(
            self.kind,
            vec![Endpoint::new("piece", piece), Endpoint::new(self.role, self.to)],
        );
        let e = match &self.face {
            Some(f) => e.attr("face", f.clone()),
            None => e,
        };
        let e = match self.line {
            Some((k, its, mine, by)) => e
                .attr("way", WAYS[k])
                .attr("its", its.name())
                .attr("mine", mine.name())
                .attr("by", by.quanta().to_string()),
            None => e,
        };
        WAYS.into_iter().zip(self.kept).fold(e, |e, (way, keep)| match keep {
            Some(k) => e.attr(way, k.to_string()),
            None => e,
        })
    }

    /// The other way: what an edge says about lining up.
    fn line_of(e: &ses_ports::Edge) -> Option<(usize, Part, Part, Length)> {
        let k = WAYS.iter().position(|w| e.attr("way") == Some(w))?;
        let by = Length::from_quanta(e.attr("by")?.parse().ok()?);
        Some((k, Part::from_name(e.attr("its")?)?, Part::from_name(e.attr("mine")?)?, by))
    }
}

/// The relationships a piece can have to other pieces and details.
const TIES: [(&str, &str); 5] = [(kinds::LINES_UP, "with"), (kinds::ON_FACE, "on"), (kinds::JOINS_FACE, "over"), (kinds::UP_TO, "to"), (kinds::MADE_TO, "detail")];

/// The edges several pieces are in together.
const SETS: [(Common, &str); 2] = [(Common::Even, kinds::EVENLY_SPACED), (Common::Same, kinds::SAME_LENGTH)];

/// The pieces as stored, each with its node and its ties.
struct Held {
    node: NodeRef,
    piece: Piece,
    ties: Vec<(EdgeId, Tie)>,
}

/// A kept view as stored, with its node and the edge to what it is held to.
struct Seen {
    node: NodeRef,
    view: View,
    edge: Option<EdgeId>,
}

/// A piece as its own record holds it.
fn bare(p: &Piece) -> Piece {
    Piece { on: None, over: None, upto: None, kept: [None; 2], ..p.clone() }
}

impl DraftService {
    pub(super) fn pulled_pieces(&self, project: NodeRef) -> SesResult<Vec<PulledPiece>> {
        pulled_pieces(self.graph.as_ref(), project)
    }

    fn load_drawing(&self, id: NodeRef) -> SesResult<DrawingRec> {
        if id.space != spaces::PULL_DRAWING.id {
            return Err(SesError::Invalid("That is not a drawing".into()));
        }
        store::read::<DrawingRec>(self.graph.as_ref(), id)?
            .ok_or_else(|| SesError::NotFound("Drawing not found".into()))
    }

    /// By piece id.
    fn drawing_pieces(&self, id: NodeRef) -> SesResult<BTreeMap<u32, Held>> {
        let recs = store::under::<PieceRec>(self.graph.as_ref(), id, &PIECE_OF)?;
        let ids: BTreeMap<NodeRef, u32> = recs.iter().map(|(n, r)| (*n, r.piece.id)).collect();
        let mut out = BTreeMap::new();
        for (node, r) in recs {
            let mut piece = r.piece;
            let mut ties = Vec::new();
            for e in self.graph.edges_at(&node, None)? {
                if e.role("piece") == Some(node)
                    && let Some((kind, role)) = TIES.into_iter().find(|t| t.0 == e.kind)
                    && let Some(to) = e.role(role)
                {
                    let kept = WAYS.map(|w| e.attr(w)?.parse().ok());
                    ties.push((e.id, Tie { kind, role, to, face: e.attr("face").map(String::from), kept, line: Tie::line_of(&e) }));
                }
            }
            let face = |role: &str| {
                let (_, t) = ties.iter().find(|(_, t)| t.role == role)?;
                Some(On { piece: *ids.get(&t.to)?, face: face_from(t.face.as_deref()?)? })
            };
            piece.on = face("on");
            piece.over = face("over");
            piece.upto = face("to");
            piece.kept = ties.iter().find(|(_, t)| t.role == "on").map(|(_, t)| t.kept).unwrap_or_default();
            for (_, t) in &ties {
                if let (Some((k, its, mine, by)), Some(&piece_id)) = (t.line, ids.get(&t.to)) {
                    piece.kept[k] = Some(Keep::With { piece: piece_id, its, mine, by });
                }
            }
            out.insert(piece.id, Held { node, piece, ties });
        }
        Ok(out)
    }

    /// The rows and pieces of one length, each with its edge.
    fn drawing_sets(&self, held: &BTreeMap<u32, Held>) -> SesResult<Vec<(EdgeId, Set)>> {
        let mut out: Vec<(EdgeId, Set)> = Vec::new();
        for h in held.values() {
            for (kind, name) in SETS {
                for e in self.graph.edges_at(&h.node, Some(name))? {
                    let members = e.attr("order").unwrap_or_default().split(' ').filter_map(|m| m.parse().ok()).collect();
                    if !out.iter().any(|(id, _)| *id == e.id) {
                        out.push((e.id, Set { kind, members }));
                    }
                }
            }
        }
        out.sort_by(|a, b| a.1.cmp(&b.1));
        Ok(out)
    }

    /// By detail id.
    fn drawing_details(&self, id: NodeRef) -> SesResult<BTreeMap<u32, (NodeRef, Detail)>> {
        let recs = store::under::<DetailRec>(self.graph.as_ref(), id, &DETAIL_OF)?;
        Ok(recs.into_iter().map(|(n, r)| (r.detail.id, (n, r.detail))).collect())
    }

    /// By view id.
    fn drawing_views(&self, id: NodeRef, held: &BTreeMap<u32, Held>, details: &BTreeMap<u32, (NodeRef, Detail)>) -> SesResult<BTreeMap<u32, Seen>> {
        let recs = store::under::<ViewRec>(self.graph.as_ref(), id, &VIEW_OF)?;
        let pieces: BTreeMap<NodeRef, u32> = held.iter().map(|(i, h)| (h.node, *i)).collect();
        let mut out = BTreeMap::new();
        for (node, r) in recs {
            let mut view = r.view;
            let edge = self.graph.edges_at(&node, Some(kinds::LOOKS_AT))?.into_iter().next();
            if let Some(at) = edge.as_ref().and_then(|e| e.role("at")) {
                let face = edge.as_ref().and_then(|e| face_from(e.attr("face")?));
                view.to = match (pieces.get(&at), face) {
                    (Some(&piece), Some(face)) => Holds::Face(On { piece, face }),
                    _ => details.iter().find(|d| d.1.0 == at).map_or(Holds::Ground, |d| Holds::Detail(*d.0)),
                };
            }
            out.insert(view.id, Seen { node, view, edge: edge.map(|e| e.id) });
        }
        Ok(out)
    }

    fn drawing_dto(&self, p: &Principal, id: NodeRef) -> SesResult<DrawingDto> {
        let rec = self.load_drawing(id)?;
        let a = self.access(p, rec.project)?;
        let held = self.drawing_pieces(id)?;
        let details = self.drawing_details(id)?;
        Ok(DrawingDto {
            id,
            project: rec.project,
            name: rec.name,
            drawing: Drawing {
                sets: self.drawing_sets(&held)?.into_iter().map(|(_, s)| s).collect(),
                views: self.drawing_views(id, &held, &details)?.into_values().map(|v| v.view).collect(),
                pieces: held.into_values().map(|h| h.piece).collect(),
                details: details.into_values().map(|(_, d)| d).collect(),
            },
            revision: rec.revision,
            updated_at: rec.updated_at,
            can_edit: Self::can_edit(p, a),
        })
    }

    pub fn list_drawings(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<DrawingSummary>> {
        self.access(p, project)?;
        let mut out = Vec::new();
        for (id, r) in store::under::<DrawingRec>(self.graph.as_ref(), project, &PULLED_FOR)? {
            // It is the model's own, and opens with the model.
            if r.model {
                continue;
            }
            let mut in_model = false;
            for n in &r.into {
                in_model |= self.graph.get(n)?.is_some();
            }
            out.push(DrawingSummary {
                in_model,
                id,
                name: r.name,
                pieces: self.graph.edges_at(&id, Some(kinds::PIECE_OF))?.len(),
                revision: r.revision,
                updated_at: r.updated_at,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    pub fn create_drawing(&self, p: &Principal, project: NodeRef, body: NewDrawing) -> SesResult<DrawingDto> {
        self.edit_access(p, project)?;
        let name = match body.name.trim() {
            "" => "New drawing",
            n => n,
        };
        let id = self.start_drawing(p, project, name, false)?;
        self.note(project, p, &format!("Started drawing {name}"));
        self.drawing_dto(p, id)
    }

    /// What is pulled in the project's model: one drawing, started the first
    /// time someone who may edit opens the model.
    pub fn model_drawing(&self, p: &Principal, project: NodeRef) -> SesResult<DrawingDto> {
        let a = self.access(p, project)?;
        let _guard = self.graph.command();
        let held = store::under::<DrawingRec>(self.graph.as_ref(), project, &PULLED_FOR)?;
        let id = match held.into_iter().find(|(_, r)| r.model) {
            Some((id, _)) => id,
            None if Self::can_edit(p, a) => self.start_drawing(p, project, "Model", true)?,
            None => return Err(SesError::NotFound("Nothing is drawn in this model yet".into())),
        };
        self.drawing_dto(p, id)
    }

    /// Bring a loose drawing into the model: its shapes go into the model's
    /// own drawing, where they were, as one assembly. The drawing stays.
    pub(super) fn bring_drawing(&self, p: &Principal, project: NodeRef, body: Bring) -> SesResult<DrawnDto> {
        let mut rec = self.load_drawing(body.id)?;
        if rec.project != project || rec.model {
            return Err(SesError::NotFound("That drawing is not in this project".into()));
        }
        for n in &rec.into {
            if self.graph.get(n)?.is_some() {
                return Err(SesError::Invalid(format!("{} is in the model already", rec.name)));
            }
        }
        let from = self.drawing_dto(p, body.id)?.drawing;
        if from.pieces.iter().all(|x| x.thing().is_some()) {
            return Err(SesError::Invalid(format!("Nothing is drawn in {}", rec.name)));
        }
        let model = self.model_drawing(p, project)?;
        let had: BTreeSet<u32> = model.drawing.pieces.iter().map(|x| x.id).collect();
        let mut drawing = model.drawing;
        drawing.append(&from);
        self.save_drawing(p, model.id, SaveDrawing { revision: model.revision, name: model.name, drawing })?;
        let new: Vec<(u32, NodeRef)> = self.drawing_pieces(model.id)?.into_iter().filter(|(id, h)| !had.contains(id) && h.piece.thing().is_none()).map(|(id, h)| (id, h.node)).collect();
        rec.into = new.iter().map(|x| x.1).collect();
        self.graph.apply(vec![store::put(body.id, &rec)?])?;
        let things = new.iter().map(|x| ses_draw::drawing::key(x.0)).collect();
        self.new_assembly(p, project, NewDrawnAssembly { revision: body.revision, name: rec.name, things })
    }

    fn start_drawing(&self, p: &Principal, project: NodeRef, name: &str, model: bool) -> SesResult<NodeRef> {
        let id = self.graph.alloc_node(spaces::PULL_DRAWING)?;
        let rec = DrawingRec {
            project,
            name: name.into(),
            revision: 1,
            model,
            into: Vec::new(),
            updated_by: Some(p.person),
            updated_at: now_ms(),
        };
        self.graph.apply(vec![
            Op::Expect { node: id, version: 0 },
            store::put(id, &rec)?,
            Op::Link(store::edge(&PULLED_FOR, id, project)),
            Op::Link(store::edge(&store::UPDATED_BY, id, p.person)),
        ])?;
        Ok(id)
    }

    pub fn get_drawing(&self, p: &Principal, id: NodeRef) -> SesResult<DrawingDto> {
        self.drawing_dto(p, id)
    }

    pub fn save_drawing(&self, p: &Principal, id: NodeRef, body: SaveDrawing) -> SesResult<DrawingDto> {
        let mut body = body;
        // Only what is stored: not old details nothing has.
        body.drawing = body.drawing.tidy();
        body.drawing.check().map_err(SesError::Invalid)?;
        let _guard = self.graph.command();
        let mut rec = self.load_drawing(id)?;
        self.edit_access(p, rec.project)?;
        if body.revision != rec.revision {
            return Err(SesError::Conflict(format!(
                "Someone saved this drawing since you opened it (revision {} is newer than {}). Reload to see their changes.",
                rec.revision, body.revision
            )));
        }
        let held = self.drawing_pieces(id)?;
        let mut nodes: BTreeMap<u32, NodeRef> = held.iter().map(|(i, h)| (*i, h.node)).collect();
        for piece in &body.drawing.pieces {
            if !nodes.contains_key(&piece.id) {
                nodes.insert(piece.id, self.graph.alloc_node(spaces::PULL_PIECE)?);
            }
        }
        let was = self.drawing_details(id)?;
        let mut details: BTreeMap<u32, NodeRef> = was.iter().map(|(i, d)| (*i, d.0)).collect();
        for d in &body.drawing.details {
            if !details.contains_key(&d.id) {
                details.insert(d.id, self.graph.alloc_node(spaces::PULL_DETAIL)?);
            }
        }
        let seen = self.drawing_views(id, &held, &was)?;
        // The model's things a new piece may stand for.
        let known: BTreeSet<String> = if body.drawing.pieces.iter().any(|x| x.thing().is_some() && !held.contains_key(&x.id)) {
            let m = self.system().load(p, rec.project)?.model;
            m.things.iter().map(|t| t.id.to_string()).collect()
        } else {
            BTreeSet::new()
        };
        let mut ops = Vec::new();
        // What goes, each edge once however many of its ends go.
        let gone: Vec<NodeRef> = held
            .iter()
            .filter(|(i, _)| body.drawing.get(**i).is_none())
            .map(|(_, h)| h.node)
            .chain(was.iter().filter(|(i, _)| body.drawing.detail(**i).is_none()).map(|(_, d)| d.0))
            .chain(seen.iter().filter(|(i, _)| body.drawing.view(**i).is_none()).map(|(_, v)| v.node))
            .collect();
        {
            let mut lost = self.lost.lock().expect("lost pieces lock");
            for (i, h) in held.iter().filter(|(i, _)| body.drawing.get(**i).is_none()) {
                let mut was_in = Vec::new();
                for (kind, role) in IN {
                    was_in.extend(self.graph.edges_at(&h.node, Some(kind))?.iter().filter_map(|e| Some((kind, role, e.role(role)?))));
                }
                if was_in.is_empty() {
                    lost.remove(&(id, *i));
                } else {
                    lost.insert((id, *i), Gone { piece: bare(&h.piece), was_in });
                }
            }
        }
        let mut cut: BTreeSet<EdgeId> = BTreeSet::new();
        for n in &gone {
            cut.extend(self.graph.edges_at(n, None)?.into_iter().map(|e| e.id));
        }
        for d in &body.drawing.details {
            let node = details[&d.id];
            let old = was.get(&d.id);
            if old.is_none_or(|o| o.1 != *d) {
                ops.push(store::put(node, &DetailRec { drawing: id, detail: d.clone() })?);
            }
            if old.is_none() {
                ops.push(Op::Link(store::edge(&DETAIL_OF, node, id)));
            }
        }
        for piece in &body.drawing.pieces {
            let node = nodes[&piece.id];
            let old = held.get(&piece.id);
            if old.is_none_or(|h| bare(&h.piece) != bare(piece)) {
                ops.push(store::put(node, &PieceRec { drawing: id, piece: bare(piece) })?);
            }
            if old.is_none() {
                ops.push(Op::Link(store::edge(&PIECE_OF, node, id)));
                let back = self.lost.lock().expect("lost pieces lock").remove(&(id, piece.id));
                for (kind, role, to) in back.filter(|b| b.piece == bare(piece)).map(|b| b.was_in).unwrap_or_default() {
                    if self.graph.get(&to)?.is_some() {
                        ops.push(Op::Link(NewEdge::new(kind, vec![Endpoint::new("thing", node), Endpoint::new(role, to)])));
                    }
                }
                // The wall it stands for, when that is still there.
                if let Some(thing) = piece.thing().filter(|k| known.contains(*k)).and_then(|k| k.parse::<NodeRef>().ok()) {
                    ops.push(Op::Link(NewEdge::new(
                        kinds::STANDS_FOR,
                        vec![Endpoint::new("piece", node), Endpoint::new("thing", thing)],
                    )));
                }
            }
            let at = |role: &'static str, kind: &'static str, on: Option<On>, kept: Kept| {
                on.map(|on| Tie { kind, role, to: nodes[&on.piece], face: Some(face_name(on.face)), kept, line: None })
            };
            let made_to = piece.detail().map(|d| Tie { kind: kinds::MADE_TO, role: "detail", to: details[&d], face: None, kept: [None; 2], line: None });
            let want: Vec<Tie> = [at("on", kinds::ON_FACE, piece.on, piece.kept.map(|k| k.filter(|k| k.with().is_none()))), at("over", kinds::JOINS_FACE, piece.over, [None; 2]), at("to", kinds::UP_TO, piece.upto, [None; 2]), made_to]
                .into_iter()
                .flatten()
                .chain(piece.kept.iter().enumerate().filter_map(|(k, keep)| match keep {
                    Some(Keep::With { piece, its, mine, by }) => Some(Tie {
                        kind: kinds::LINES_UP,
                        role: "with",
                        to: nodes[piece],
                        face: None,
                        kept: [None; 2],
                        line: Some((k, *its, *mine, *by)),
                    }),
                    _ => None,
                }))
                .collect();
            let have: &[(EdgeId, Tie)] = old.map(|h| h.ties.as_slice()).unwrap_or_default();
            cut.extend(have.iter().filter(|(_, t)| !want.contains(t)).map(|(e, _)| *e));
            ops.extend(want.iter().filter(|t| !have.iter().any(|(_, h)| h == *t)).map(|t| Op::Link(t.edge(node))));
        }
        for v in &body.drawing.views {
            let old = seen.get(&v.id);
            let node = match old {
                Some(o) => o.node,
                None => self.graph.alloc_node(spaces::PULL_VIEW)?,
            };
            let bare = |v: &View| View { to: Holds::Ground, ..v.clone() };
            if old.is_none_or(|o| bare(&o.view) != bare(v)) {
                ops.push(store::put(node, &ViewRec { drawing: id, view: bare(v) })?);
            }
            if old.is_none() {
                ops.push(Op::Link(store::edge(&VIEW_OF, node, id)));
            }
            if old.is_some_and(|o| o.view.to == v.to) {
                continue;
            }
            cut.extend(old.and_then(|o| o.edge));
            let (at, face) = match v.to {
                Holds::Ground => continue,
                Holds::Face(on) => (nodes[&on.piece], Some(face_name(on.face))),
                Holds::Detail(d) => (details[&d], None),
            };
            let e = NewEdge::new(kinds::LOOKS_AT, vec![Endpoint::new("view", node), Endpoint::new("at", at)]);
            ops.push(Op::Link(match face {
                Some(f) => e.attr("face", f),
                None => e,
            }));
        }
        let had = self.drawing_sets(&held)?;
        cut.extend(had.iter().filter(|(_, s)| !body.drawing.sets.contains(s)).map(|(e, _)| *e));
        for s in body.drawing.sets.iter().filter(|s| !had.iter().any(|(e, h)| h == *s && !cut.contains(e))) {
            let kind = SETS.iter().find(|k| k.0 == s.kind).map(|k| k.1).unwrap_or_default();
            let order: Vec<String> = s.members.iter().map(u32::to_string).collect();
            let ends = s.members.iter().map(|m| Endpoint::new("member", nodes[m])).collect();
            ops.push(Op::Link(NewEdge::new(kind, ends).attr("order", order.join(" "))));
        }
        // Old ties first, then the nodes that held them.
        let mut ops: Vec<Op> = cut
            .into_iter()
            .map(Op::Unlink)
            .chain(gone.into_iter().map(|node| Op::Delete { node }))
            .chain(ops)
            .collect();
        let name = match body.name.trim() {
            "" => rec.name.clone(),
            n => n.to_string(),
        };
        if ops.is_empty() && name == rec.name {
            return self.drawing_dto(p, id);
        }
        rec.name = name;
        rec.revision += 1;
        rec.updated_by = Some(p.person);
        rec.updated_at = now_ms();
        ops.push(store::put(id, &rec)?);
        store::set(self.graph.as_ref(), &store::UPDATED_BY, id, Some(p.person), &mut ops)?;
        self.graph.apply(ops)?;
        self.drawing_dto(p, id)
    }

    pub fn delete_drawing(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        let _guard = self.graph.command();
        let rec = self.load_drawing(id)?;
        self.edit_access(p, rec.project)?;
        let mut edges = BTreeMap::new();
        let mut gone = vec![id];
        let (held, details) = (self.drawing_pieces(id)?, self.drawing_details(id)?);
        gone.extend(self.drawing_views(id, &held, &details)?.into_values().map(|v| v.node));
        gone.extend(held.into_values().map(|h| h.node));
        gone.extend(details.into_values().map(|d| d.0));
        for n in &gone {
            for e in self.graph.edges_at(n, None)? {
                edges.insert(e.id, ());
            }
        }
        let mut ops: Vec<Op> = edges.into_keys().map(Op::Unlink).collect();
        ops.extend(gone.into_iter().map(|node| Op::Delete { node }));
        self.graph.apply(ops)?;
        self.note(rec.project, p, &format!("Removed drawing {}", rec.name));
        Ok(())
    }
}

pub(super) fn register_documents(docs: &ses_ports::Documents) {
    docs.register(spaces::PULL_DRAWING, |g, node, _| {
        Ok(store::read::<DrawingRec>(g, *node)
            .map_err(|e| ses_ports::GraphError::Codec(e.to_string()))?
            .map(|rec| ses_ports::Doc::project(rec.project, crate::keys::drawing(node), rec.revision as u64))
            .into_iter()
            .collect())
    });
}
