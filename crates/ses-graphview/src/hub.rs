//! Many sources, one scene (ADR 0038, step G3).
//!
//! The composition root hands the hub every [`GraphSource`]; the hub asks
//! each for its part of one project, assembles them into one lens and
//! builds the scene the request asks for. It knows no suite by name.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use ses_ports::describe::{AxisDecl, GraphSource, LinkDecl};
use ses_ports::{NodeRef, Principal, SesError, SesResult};

use crate::assemble::assemble;
use crate::axis::{AxisMap, SUITE_AXIS};
use crate::build::{Input, build};
use crate::scene::GraphScene;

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
}

impl GraphHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, source: Arc<dyn GraphSource>) -> Self {
        self.sources.push(source);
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
                    parts.push(part);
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
}
