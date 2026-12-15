//! "Where is this value used?" read along graph links (ADR 0062).
//!
//! From a shared value or a pick node: the calcs whose input *is* it
//! (`calc.link`, or the `calc.input` binding evaluation records), then the
//! calcs that read those calcs (`calc.input`), and the things each calc
//! checks (`check.of`). Every step is an edge; nothing is stored here.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::describe::{Tone, UseNode};
use ses_ports::{NodeRef, Principal, SesResult};

use super::{CalcStore, Currents, check_project_access};
use crate::kinds;

/// Calcs deeper than this are summarised, so a loop of reads or a very long
/// chain cannot make an endless tree.
const MAX_DEPTH: usize = 6;

/// The words for a binding's port: `field:/span_ft` reads as `/span_ft`.
fn field_word(port: &str) -> String {
    port.strip_prefix("field:").unwrap_or(port).to_string()
}

impl CalcStore {
    /// `source` as the root of its "used by" tree: a shared value, a pick or
    /// a calc, named from its own node, with [`Self::used_by`] below it.
    pub fn used_by_tree(&self, p: &Principal, source: NodeRef) -> SesResult<UseNode> {
        let graph = self.graph.as_ref();
        let mut root = UseNode {
            node: Some(source),
            ..UseNode::default()
        };
        if let Some(v) = ses_codes::read_value(graph, &source)? {
            if let Some(owner) = ses_codes::owner_of(graph, &source)? {
                check_project_access(graph, p, owner, false)?;
            }
            root.title = v.label;
            root.kind = "Shared value".into();
            root.detail = format!("{} {}", v.value, v.unit).trim().to_string();
        } else if let Some(pick) = ses_codes::picks::read_pick(graph, &source)? {
            root.title = pick.criterion_label;
            root.kind = "Project choice".into();
            root.detail = pick.label;
        } else if let Ok((project, rec)) = self.load(source) {
            check_project_access(graph, p, project, false)?;
            root.title = rec.title.clone();
            root.kind = "Calculation".into();
        } else {
            return Err(ses_ports::SesError::NotFound("Nothing to follow from that node.".into()));
        }
        root.children = self.used_by(p, source)?;
        Ok(root)
    }

    /// The calcs (and what they check) that read `source`, as trees, one per
    /// reader, nearest first. Calcs `p` may not see are left out.
    pub fn used_by(&self, p: &Principal, source: NodeRef) -> SesResult<Vec<UseNode>> {
        let mut seen = BTreeSet::from([source]);
        let mut names = BTreeMap::new();
        self.readers(p, source, 0, &mut seen, &mut names)
    }

    /// Calcs that read `node` directly, each with its own readers below.
    fn readers(
        &self,
        p: &Principal,
        node: NodeRef,
        depth: usize,
        seen: &mut BTreeSet<NodeRef>,
        names: &mut BTreeMap<NodeRef, BTreeMap<NodeRef, String>>,
    ) -> SesResult<Vec<UseNode>> {
        // consumer -> the words for how it reads `node`.
        let mut by: BTreeMap<NodeRef, BTreeSet<String>> = BTreeMap::new();
        for e in self.graph.edges_at(&node, Some(kinds::LINK))? {
            if e.role("source") != Some(node) {
                continue;
            }
            if let Some(c) = e.role("consumer") {
                let w = e.attr("field").map(field_word).unwrap_or_default();
                by.entry(c).or_default().insert(w);
            }
        }
        for e in self.graph.edges_at(&node, Some(kinds::INPUT))? {
            if e.role("source") != Some(node) {
                continue;
            }
            if let Some(c) = e.role("consumer") {
                let w = e.attr("port").map(field_word).unwrap_or_default();
                by.entry(c).or_default().insert(w);
            }
        }
        let mut out = Vec::new();
        for (calc, words) in by {
            if !seen.insert(calc) {
                continue;
            }
            let Ok((project, rec)) = self.load(calc) else {
                continue;
            };
            if check_project_access(self.graph.as_ref(), p, project, false).is_err() {
                continue;
            }
            let dto = self.dto(calc, project, &rec, &mut Currents::new())?;
            let words: Vec<String> = words.into_iter().filter(|w| !w.is_empty()).collect();
            let via = if words.is_empty() {
                "reads it".to_string()
            } else {
                format!("reads it as {}", words.join(", "))
            };
            let (detail, tone) = match (dto.passes, dto.stale) {
                (Some(false), _) => ("fails".to_string(), Tone::Bad),
                (_, true) => ("stale: run it again".to_string(), Tone::Warn),
                (Some(true), false) => ("passes".to_string(), Tone::Good),
                (None, false) => (String::new(), Tone::Neutral),
            };
            let mut children = self.checked(calc, project, names)?;
            if depth + 1 < MAX_DEPTH {
                children.extend(self.readers(p, calc, depth + 1, seen, names)?);
            } else if !self.graph.edges_at(&calc, Some(kinds::INPUT))?.is_empty() {
                children.push(UseNode {
                    title: "…and calcs further on".into(),
                    kind: "More".into(),
                    ..UseNode::default()
                });
            }
            out.push(UseNode {
                node: Some(calc),
                title: dto.title.clone(),
                kind: dto.method_name.clone(),
                via,
                detail,
                tone,
                open: Some(format!("/projects/{project}/engineering/runs/{calc}")),
                children,
            });
        }
        out.sort_by(|a, b| a.title.cmp(&b.title));
        Ok(out)
    }

    /// The things `calc` checks (`check.of`), named from the system store.
    fn checked(
        &self,
        calc: NodeRef,
        project: NodeRef,
        names: &mut BTreeMap<NodeRef, BTreeMap<NodeRef, String>>,
    ) -> SesResult<Vec<UseNode>> {
        let mut out = Vec::new();
        for e in self.graph.edges_at(&calc, Some(kinds::CHECK_OF))? {
            if e.role("check") != Some(calc) {
                continue;
            }
            let Some(thing) = e.role("thing") else {
                continue;
            };
            if !names.contains_key(&project) {
                let about = match &self.things {
                    Some(r) => r.about(project).unwrap_or_default(),
                    None => Vec::new(),
                };
                names.insert(
                    project,
                    about.into_iter().map(|a| (a.thing, format!("{} ({})", a.name, a.kind))).collect(),
                );
            }
            let title = names
                .get(&project)
                .and_then(|m| m.get(&thing).cloned())
                .unwrap_or_else(|| format!("Thing {thing}"));
            let via = match e.attr("role") {
                Some(r) if !r.is_empty() => format!("checks it as {r}"),
                _ => "checks it".to_string(),
            };
            out.push(UseNode {
                node: Some(thing),
                title,
                kind: "Thing".into(),
                via,
                ..UseNode::default()
            });
        }
        out.sort_by(|a, b| a.title.cmp(&b.title));
        Ok(out)
    }
}
