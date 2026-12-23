//! Drawings made by pulling (`ses_draw`, ADR 0128).
//!
//! A drawing is one node; each piece is its own small node. What a piece
//! sits on is a relationship (`draft.on_face`), not a field, so the graph
//! can answer "what sits on this column" and another suite can read the
//! same pieces. The same edge says what keeps the piece there, each way
//! along that face (ADR 0137). What its end runs up to (ADR 0139), a joint's
//! other face and the detail it is made to (ADR 0134) are relationships too. Nothing stores where a piece is in space. A save writes
//! only the pieces that changed.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_draw::{Detail, Drawing, FaceId, Kept, On, Piece};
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
        WAYS.into_iter().zip(self.kept).fold(e, |e, (way, keep)| match keep {
            Some(k) => e.attr(way, k.to_string()),
            None => e,
        })
    }
}

/// The relationships a piece can have to other pieces and details.
const TIES: [(&str, &str); 4] = [(kinds::ON_FACE, "on"), (kinds::JOINS_FACE, "over"), (kinds::UP_TO, "to"), (kinds::MADE_TO, "detail")];

/// The pieces as stored, each with its node and its ties.
struct Held {
    node: NodeRef,
    piece: Piece,
    ties: Vec<(EdgeId, Tie)>,
}

/// A piece as its own record holds it.
fn bare(p: &Piece) -> Piece {
    Piece { on: None, over: None, upto: None, kept: [None; 2], ..p.clone() }
}

impl DraftService {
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
                    ties.push((e.id, Tie { kind, role, to, face: e.attr("face").map(String::from), kept }));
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
            out.insert(piece.id, Held { node, piece, ties });
        }
        Ok(out)
    }

    /// By detail id.
    fn drawing_details(&self, id: NodeRef) -> SesResult<BTreeMap<u32, (NodeRef, Detail)>> {
        let recs = store::under::<DetailRec>(self.graph.as_ref(), id, &DETAIL_OF)?;
        Ok(recs.into_iter().map(|(n, r)| (r.detail.id, (n, r.detail))).collect())
    }

    fn drawing_dto(&self, p: &Principal, id: NodeRef) -> SesResult<DrawingDto> {
        let rec = self.load_drawing(id)?;
        let a = self.access(p, rec.project)?;
        Ok(DrawingDto {
            id,
            project: rec.project,
            name: rec.name,
            drawing: Drawing {
                pieces: self.drawing_pieces(id)?.into_values().map(|h| h.piece).collect(),
                details: self.drawing_details(id)?.into_values().map(|(_, d)| d).collect(),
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
            out.push(DrawingSummary {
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

    fn start_drawing(&self, p: &Principal, project: NodeRef, name: &str, model: bool) -> SesResult<NodeRef> {
        let id = self.graph.alloc_node(spaces::PULL_DRAWING)?;
        let rec = DrawingRec {
            project,
            name: name.into(),
            revision: 1,
            model,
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
            .collect();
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
                // The wall it stands for, when that is still there.
                if let Some(thing) = piece.thing().filter(|k| known.contains(*k)).and_then(|k| k.parse::<NodeRef>().ok()) {
                    ops.push(Op::Link(NewEdge::new(
                        kinds::STANDS_FOR,
                        vec![Endpoint::new("piece", node), Endpoint::new("thing", thing)],
                    )));
                }
            }
            let at = |role: &'static str, kind: &'static str, on: Option<On>, kept: Kept| {
                on.map(|on| Tie { kind, role, to: nodes[&on.piece], face: Some(face_name(on.face)), kept })
            };
            let made_to = piece.detail().map(|d| Tie { kind: kinds::MADE_TO, role: "detail", to: details[&d], face: None, kept: [None; 2] });
            let want: Vec<Tie> = [at("on", kinds::ON_FACE, piece.on, piece.kept), at("over", kinds::JOINS_FACE, piece.over, [None; 2]), at("to", kinds::UP_TO, piece.upto, [None; 2]), made_to]
                .into_iter()
                .flatten()
                .collect();
            let have: &[(EdgeId, Tie)] = old.map(|h| h.ties.as_slice()).unwrap_or_default();
            cut.extend(have.iter().filter(|(_, t)| !want.contains(t)).map(|(e, _)| *e));
            ops.extend(want.iter().filter(|t| !have.iter().any(|(_, h)| h == *t)).map(|t| Op::Link(t.edge(node))));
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
        gone.extend(self.drawing_pieces(id)?.into_values().map(|h| h.node));
        gone.extend(self.drawing_details(id)?.into_values().map(|d| d.0));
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
