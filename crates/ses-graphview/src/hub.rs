//! Many sources, one scene (ADR 0038, step G3).
//!
//! The composition root hands the hub every [`GraphSource`]; the hub asks
//! each for its part of one project, assembles them into one lens and
//! builds the scene the request asks for. It knows no suite by name.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ses_ports::describe::{AxisDecl, GraphPart, GraphSource, LinkDecl, offer};
use ses_ports::{EdgeId, NodeRef, Principal, SesError, SesResult};

use crate::assemble::assemble;
use crate::axis::{AxisMap, SUITE_AXIS};
use crate::build::{Input, build};
use crate::scene::GraphScene;

/// A link a person drew: `from` is the declaration's `from_role` end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawnLink {
    pub kind: String,
    pub from: NodeRef,
    pub to: NodeRef,
}

/// What a node editor window asks for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneRequest {
    #[serde(default)]
    pub axes: AxisMap,
    /// The card being looked into (None: the top).
    #[serde(default)]
    pub scope: Option<NodeRef>,
    #[serde(default)]
    pub pins: BTreeMap<NodeRef, [f64; 2]>,
    #[serde(default)]
    pub open: BTreeSet<NodeRef>,
    /// Suites left out of this view.
    #[serde(default)]
    pub hide: BTreeSet<String>,
    /// Where a person moved a card in the 3D editor, from where the axes
    /// put it (x, y, z; the editor's units). The scene is laid out as if
    /// these were not there; the 3D editor adds them, and a saved view
    /// keeps them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub moves: BTreeMap<NodeRef, [f64; 3]>,
}

/// The scene, and what the window needs to offer the next step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneReply {
    pub scene: GraphScene,
    /// Every axis a person may pick, `suite` first.
    pub axes: Vec<AxisDecl>,
    /// Every link kind the sources declare (see `offer`).
    pub links: Vec<LinkDecl>,
    /// Change-feed keys to follow; reload the scene when one moves.
    pub follow: Vec<String>,
    /// A source that could not answer, and why. The rest are still drawn.
    pub missing: Vec<String>,
}

#[derive(Default, Clone)]
pub struct GraphHub {
    sources: Vec<Arc<dyn GraphSource>>,
    /// Asked only by [`Self::around`].
    beside: Vec<Arc<dyn GraphSource>>,
}

impl GraphHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, source: Arc<dyn GraphSource>) -> Self {
        self.sources.push(source);
        self
    }

    /// A source that tells about its nodes beside a page ([`Self::around`])
    /// and is not drawn in the editor: a project's files and invoices would
    /// bury its building there (ADR 0228).
    pub fn with_beside(mut self, source: Arc<dyn GraphSource>) -> Self {
        self.beside.push(source);
        self
    }

    pub fn suites(&self) -> Vec<&'static str> {
        self.sources.iter().map(|s| s.suite()).collect()
    }

    /// Every axis and link kind, without reading a project.
    pub fn declarations(&self) -> (Vec<AxisDecl>, Vec<LinkDecl>) {
        let mut axes = vec![AxisDecl::new(SUITE_AXIS, "Suite")];
        let mut links = Vec::new();
        for s in &self.sources {
            for a in s.axes() {
                if !axes.iter().any(|b| b.id == a.id) {
                    axes.push(a);
                }
            }
            links.extend(s.link_kinds());
        }
        (axes, links)
    }

    /// One project's scene. A source that is refused or fails is listed in
    /// `missing`; when every source fails, the first error is returned.
    pub fn scene(
        &self,
        p: &Principal,
        project: NodeRef,
        req: &SceneRequest,
    ) -> SesResult<SceneReply> {
        let (axes, links) = self.declarations();
        let (parts, mut follow, missing) = self.gather(p, project, req)?;
        let all = assemble(&parts);
        let scene = build(&Input {
            view: &all.view,
            nodes: &all.nodes,
            links: &links,
            scope: req.scope,
            axes: &req.axes,
            pins: &req.pins,
            open: &req.open,
        });
        follow.sort();
        follow.dedup();
        Ok(SceneReply {
            scene,
            axes,
            links,
            follow,
            missing,
        })
    }

    /// One project's graph for the 3D graph editor (ADR 0111): the same
    /// parts as [`Self::scene`], as places and links with no layout.
    pub fn model(&self, p: &Principal, project: NodeRef, req: &SceneRequest) -> SesResult<ses_graph3d::GraphModel> {
        let (_, links) = self.declarations();
        let (parts, _, missing) = self.gather(p, project, req)?;
        let all = assemble(&parts);
        let mut m = crate::model::model(&all, &links, req.scope);
        m.missing.extend(missing);
        Ok(m)
    }

    /// Every source's part (and what is inside the scope and the open
    /// cards), what to follow for changes, and what could not be read.
    #[allow(clippy::type_complexity)]
    fn gather(&self, p: &Principal, project: NodeRef, req: &SceneRequest) -> SesResult<(Vec<GraphPart>, Vec<String>, Vec<String>)> {
        let mut parts = Vec::new();
        let mut follow = Vec::new();
        let mut missing = Vec::new();
        let mut first: Option<SesError> = None;
        let mut asked = 0;
        for s in &self.sources {
            if req.hide.contains(s.suite()) {
                continue;
            }
            asked += 1;
            match s.part(p, project) {
                Ok(part) => {
                    follow.extend(s.follow(project, &part));
                    // What is inside the card looked into and the open
                    // cards, built only for those (ADR 0100).
                    // A card inside an opened card can be opened too (a
                    // material inside a page): keep asking while opening
                    // shows more of the cards looked for.
                    let mut look: Vec<NodeRef> = req.scope.into_iter().collect();
                    look.extend(req.open.iter().copied());
                    let mut known: std::collections::BTreeSet<NodeRef> = part.nodes.keys().copied().collect();
                    parts.push(part);
                    loop {
                        let (ready, wait): (Vec<NodeRef>, Vec<NodeRef>) =
                            look.into_iter().partition(|n| known.contains(n));
                        look = wait;
                        if ready.is_empty() {
                            break;
                        }
                        for n in ready {
                            match s.inside(p, project, n) {
                                Ok(Some(inner)) => {
                                    known.extend(inner.nodes.keys().copied());
                                    parts.push(inner);
                                }
                                Ok(None) => {}
                                Err(e) => missing.push(format!("{} inside {n}: {e}", s.suite())),
                            }
                        }
                    }
                }
                Err(e) => {
                    missing.push(format!("{}: {e}", s.suite()));
                    first.get_or_insert(e);
                }
            }
        }
        if asked > 0 && parts.is_empty() {
            return Err(first.expect("a source failed"));
        }
        Ok((parts, follow, missing))
    }

    fn parts(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<GraphPart>> {
        let mut parts = Vec::new();
        let mut first = None;
        for s in &self.sources {
            match s.part(p, project) {
                Ok(part) => parts.push(part),
                Err(e) => {
                    first.get_or_insert(e);
                }
            }
        }
        match (parts.is_empty(), first) {
            (true, Some(e)) => Err(e),
            _ => Ok(parts),
        }
    }

    /// One node and everything one step from it, across every suite that
    /// answers for `p` (see [`crate::around`]).
    pub fn around(
        &self,
        p: &Principal,
        project: NodeRef,
        node: NodeRef,
    ) -> SesResult<ses_ports::describe::Around> {
        // Refused here when `p` may not read the project.
        let mut parts = self.parts(p, project)?;
        let (_, mut links) = self.declarations();
        for s in &self.sources {
            // The part itself answered, or its suite is not for `p`.
            if let Ok(own) = s.on_project(p, project) {
                parts.push(ses_ports::describe::GraphPart { links: own, ..Default::default() });
            }
        }
        for s in &self.beside {
            // A suite that is not for `p` (invoices) says nothing.
            if let Ok(part) = s.part(p, project) {
                links.extend(s.link_kinds());
                parts.push(part);
            }
        }
        Ok(crate::around::around(&parts, &links, node))
    }

    /// `p` may read `project` (some source answers for them).
    pub fn readable(&self, p: &Principal, project: NodeRef) -> SesResult<()> {
        self.parts(p, project).map(|_| ())
    }

    /// The link kinds a person may draw from `from` to `to`, best first.
    pub fn offers(
        &self,
        p: &Principal,
        project: NodeRef,
        from: NodeRef,
        to: NodeRef,
    ) -> SesResult<Vec<LinkDecl>> {
        let parts = self.parts(p, project)?;
        let all = assemble(&parts);
        let (_, decls) = self.declarations();
        let (Some(a), Some(b)) = (all.nodes.get(&from), all.nodes.get(&to)) else {
            return Err(SesError::NotFound(
                "That card is not in this project's graph.".into(),
            ));
        };
        Ok(offer(&decls, a, b).into_iter().cloned().collect())
    }

    /// Send a drawn link to the source that owns its kind, after checking
    /// that some suite declares it between these two cards.
    pub fn link(&self, p: &Principal, project: NodeRef, drawn: &DrawnLink) -> SesResult<()> {
        if drawn.from == drawn.to {
            return Err(SesError::Invalid(
                "A card cannot be linked to itself.".into(),
            ));
        }
        let offered = self.offers(p, project, drawn.from, drawn.to)?;
        let Some(decl) = offered.iter().find(|d| d.kind == drawn.kind) else {
            return Err(SesError::Invalid(format!(
                "No suite draws a {} link between these two cards.",
                drawn.kind
            )));
        };
        let owner = self.owner(&decl.suite, &decl.kind)?;
        owner.link(p, project, &decl.kind, drawn.from, drawn.to)
    }

    /// Take a link away through the source that owns its kind.
    pub fn unlink(&self, p: &Principal, project: NodeRef, edge: EdgeId) -> SesResult<()> {
        let parts = self.parts(p, project)?;
        let Some(found) = parts
            .iter()
            .flat_map(|x| &x.links)
            .find(|e| e.id == edge)
            .cloned()
        else {
            return Err(SesError::NotFound(
                "That link is not in this project's graph.".into(),
            ));
        };
        let (_, decls) = self.declarations();
        let Some(decl) = decls.iter().find(|d| d.covers(&found.kind)) else {
            return Err(SesError::Invalid(format!(
                "No suite owns {} links.",
                found.kind
            )));
        };
        self.owner(&decl.suite, &found.kind)?
            .unlink(p, project, &found)
    }

    fn owner(&self, suite: &str, kind: &str) -> SesResult<&Arc<dyn GraphSource>> {
        self.sources
            .iter()
            .find(|s| s.suite() == suite && s.link_kinds().iter().any(|d| d.covers(kind)))
            .ok_or_else(|| SesError::Invalid(format!("No suite owns {kind} links.")))
    }
}
