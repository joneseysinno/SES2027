//! Drawings made by pulling (`ses_draw`, ADR 0128).
//!
//! A drawing is one node; each piece is its own small node. What a piece
//! sits on is a relationship (`draft.on_face`), not a field, so the graph
//! can answer "what sits on this column" and another suite can read the
//! same pieces. Nothing stores where a piece is in space. A save writes
//! only the pieces that changed.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_draw::{Drawing, FaceId, On, Piece};
use ses_ports::{Edge, Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces};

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

/// A piece without what it sits on (that is an edge).
#[derive(Serialize, Deserialize, Clone)]
struct PieceRec {
    drawing: NodeRef,
    #[serde(flatten)]
    piece: Piece,
}

const PULLED_FOR: Ref = r("project", kinds::PULLED_FOR, "drawing", "project", false);
const PIECE_OF: Ref = r("drawing", kinds::PIECE_OF, "piece", "drawing", false);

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

/// The pieces as stored, each with its node and the edge to what it is on.
struct Held {
    node: NodeRef,
    piece: Piece,
    on: Option<Edge>,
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
            let on = self
                .graph
                .edges_at(&node, Some(kinds::ON_FACE))?
                .into_iter()
                .find(|e| e.role("piece") == Some(node));
            piece.on = on.as_ref().and_then(|e| {
                Some(On {
                    piece: *ids.get(&e.role("on")?)?,
                    face: face_from(e.attr("face")?)?,
                })
            });
            out.insert(piece.id, Held { node, piece, on });
        }
        Ok(out)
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
        // The model's things a new piece may stand for.
        let known: BTreeSet<String> = if body.drawing.pieces.iter().any(|x| x.thing().is_some() && !held.contains_key(&x.id)) {
            let m = self.system().load(p, rec.project)?.model;
            m.things.iter().map(|t| t.id.to_string()).collect()
        } else {
            BTreeSet::new()
        };
        let mut ops = Vec::new();
        for (i, h) in &held {
            if body.drawing.get(*i).is_none() {
                for e in self.graph.edges_at(&h.node, None)? {
                    // An edge between two pieces that both go is met twice.
                    let twice = e.role("on") == Some(h.node)
                        && held.iter().any(|(j, o)| e.role("piece") == Some(o.node) && body.drawing.get(*j).is_none());
                    // A piece that stays unlinks its own old edge below.
                    let stays = e.role("on") == Some(h.node)
                        && held.iter().any(|(j, o)| e.role("piece") == Some(o.node) && body.drawing.get(*j).is_some());
                    if !twice && !stays {
                        ops.push(Op::Unlink(e.id));
                    }
                }
                ops.push(Op::Delete { node: h.node });
            }
        }
        for piece in &body.drawing.pieces {
            let node = nodes[&piece.id];
            let old = held.get(&piece.id);
            let bare = Piece { on: None, ..piece.clone() };
            if old.is_none_or(|h| Piece { on: None, ..h.piece.clone() } != bare) {
                ops.push(store::put(node, &PieceRec { drawing: id, piece: bare })?);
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
            if old.and_then(|h| h.piece.on) != piece.on {
                if let Some(e) = old.and_then(|h| h.on.as_ref()) {
                    ops.push(Op::Unlink(e.id));
                }
                if let Some(on) = piece.on {
                    ops.push(Op::Link(
                        NewEdge::new(
                            kinds::ON_FACE,
                            vec![Endpoint::new("piece", node), Endpoint::new("on", nodes[&on.piece])],
                        )
                        .attr("face", face_name(on.face)),
                    ));
                }
            }
        }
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
