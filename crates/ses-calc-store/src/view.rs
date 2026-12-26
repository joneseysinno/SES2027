//! Calculations as a part of the node editor's graph (ADR 0038, step G2).
//!
//! One card per calc. Its wires are what it read (`calc.input`) and the
//! shared values it is tied to (`calc.link`). Axes: flow order (a calc that
//! reads another calc sits after it) and check status.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::describe::{AxisDecl, AxisValue, GraphPart, GraphSource, LinkDecl, NodeInfo, Tone};
use ses_ports::{GraphExt, NodeRef, Principal, SesResult};

use crate::dto::CalcNodeDto;
use crate::kinds;
use crate::store::CalcStore;

/// The suite that shows calcs.
pub const SUITE: &str = "analysis";

/// Axis ids this source fills.
pub mod axes {
    /// 0 for a calc that reads no other calc, then one more per step.
    pub const FLOW_ORDER: &str = "flow_order";
    /// Fails, stale, no check, OK (worst first).
    pub const CHECK_STATUS: &str = "check_status";
}

fn status(calc: &CalcNodeDto) -> (AxisValue, Tone) {
    match (calc.passes, calc.stale) {
        (Some(false), _) => (AxisValue::rank(0, "Fails"), Tone::Bad),
        (_, true) => (AxisValue::rank(1, "Stale"), Tone::Warn),
        (None, false) => (AxisValue::rank(2, "No check"), Tone::Neutral),
        (Some(true), false) => (AxisValue::rank(3, "OK"), Tone::Good),
    }
}

/// Steps from a calc that reads no other calc. A cycle stops counting.
fn order(reads: &BTreeMap<NodeRef, BTreeSet<NodeRef>>) -> BTreeMap<NodeRef, i64> {
    fn depth(
        n: NodeRef,
        reads: &BTreeMap<NodeRef, BTreeSet<NodeRef>>,
        memo: &mut BTreeMap<NodeRef, i64>,
        stack: &mut BTreeSet<NodeRef>,
    ) -> i64 {
        if let Some(d) = memo.get(&n) {
            return *d;
        }
        if !stack.insert(n) {
            return 0;
        }
        let d = reads
            .get(&n)
            .into_iter()
            .flatten()
            .map(|s| depth(*s, reads, memo, stack) + 1)
            .max()
            .unwrap_or(0);
        stack.remove(&n);
        memo.insert(n, d);
        d
    }
    let mut memo = BTreeMap::new();
    for n in reads.keys() {
        depth(*n, reads, &mut memo, &mut BTreeSet::new());
    }
    memo
}

impl GraphSource for CalcStore {
    fn suite(&self) -> &'static str {
        SUITE
    }

    fn link_kinds(&self) -> Vec<LinkDecl> {
        vec![
            LinkDecl::new(kinds::ABOUT, SUITE, "For", "run", "project").reaching(&["projects"]),
            LinkDecl::new(kinds::INPUT, SUITE, "Reads", "source", "consumer"),
            LinkDecl::new(kinds::LINK, SUITE, "Is", "source", "consumer"),
            LinkDecl::new(kinds::CHECK_OF, SUITE, "Checks", "check", "thing"),
            LinkDecl::new(kinds::PAGE_FEEDS, SUITE, "Feeds", "value", "compute"),
            LinkDecl::new(kinds::PAGE_MAKES, SUITE, "Makes", "compute", "value"),
            LinkDecl::new(kinds::PAGE_CITES, SUITE, "Cites", "compute", "provision"),
            LinkDecl::new(kinds::PAGE_IS, SUITE, "Is", "compute", "provision"),
            LinkDecl::new(kinds::PAGE_KEYS, SUITE, "Looks up by", "compute", "key"),
        ]
    }

    fn on_project(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<ses_ports::Edge>> {
        self.list(p, project)?;
        Ok(self.graph().edges_at(&project, Some(kinds::ABOUT))?)
    }

    fn axes(&self) -> Vec<AxisDecl> {
        vec![
            AxisDecl::new(axes::FLOW_ORDER, "Flow order"),
            AxisDecl::new(axes::CHECK_STATUS, "Check status"),
        ]
    }

    fn inside(&self, p: &Principal, _project: NodeRef, node: NodeRef) -> SesResult<Option<GraphPart>> {
        // A species key on a page opens into its material higraph (ADR 0106).
        if node.space == ses_codes::CODE_LIBRARY.id {
            return Ok(match self.graph().get_cbor::<ses_codes::store::LibRec>(&node)? {
                Some(ses_codes::store::LibRec::Key { axis, text }) if axis == "species" => {
                    ses_codes::material::current(self.graph(), &text)?.map(|m| ses_codes::material::part(&m))
                }
                _ => None,
            });
        }
        if node.space != ses_ports::spaces::ANALYSIS_RUN.id {
            return Ok(None);
        }
        Ok(self.page(p, node)?.map(|dto| page_part(&dto)))
    }

    fn follow(&self, _project: NodeRef, part: &GraphPart) -> Vec<String> {
        part.nodes.keys().map(crate::keys::node).collect()
    }

    fn part(&self, p: &Principal, project: NodeRef) -> SesResult<GraphPart> {
        let calcs = self.list(p, project)?;
        let ids: BTreeSet<NodeRef> = calcs.iter().map(|c| c.id).collect();
        let mut part = GraphPart::default();
        let mut reads: BTreeMap<NodeRef, BTreeSet<NodeRef>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for calc in &calcs {
            reads.entry(calc.id).or_default();
            // What it checks: the thing is another suite's node.
            for edge in self.graph().edges_at(&calc.id, Some(kinds::CHECK_OF))? {
                if edge.role("check") == Some(calc.id) && seen.insert(edge.id) {
                    part.links.push(edge);
                }
            }
            for kind in [kinds::INPUT, kinds::LINK] {
                for edge in self.graph().edges_at(&calc.id, Some(kind))? {
                    if edge.role("consumer") != Some(calc.id) {
                        continue;
                    }
                    if let Some(source) = edge.role("source")
                        && ids.contains(&source)
                    {
                        reads.entry(calc.id).or_default().insert(source);
                    }
                    if seen.insert(edge.id) {
                        part.links.push(edge);
                    }
                }
            }
        }
        let order = order(&reads);
        for calc in &calcs {
            let (check, tone) = status(calc);
            let title = if calc.title.is_empty() {
                calc.method_name.clone()
            } else {
                calc.title.clone()
            };
            let step = order.get(&calc.id).copied().unwrap_or(0);
            let info = NodeInfo {
                subtitle: calc.method_name.clone(),
                ..NodeInfo::new(title, SUITE)
            }
            .badge(&check.label, tone)
            .axis(
                axes::FLOW_ORDER,
                AxisValue::rank(step, format!("Step {}", step + 1)),
            )
            .axis(axes::CHECK_STATUS, check)
            .opens_at(format!("/projects/{project}/engineering/runs/{}", calc.id));
            part.nodes.insert(calc.id, info);
        }
        Ok(part)
    }
}

/// FNV-1a over the parts: page item ids are a hash of the calc and the
/// item, so the same item keeps its id between scenes (pins hold).
fn hash(parts: &[&[u8]]) -> u128 {
    let mut h: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for part in parts {
        for b in *part {
            h ^= *b as u128;
            h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    h.max(1)
}

/// The node id of one page item (`pod`, `value`, `compute`).
pub fn page_item(calc: NodeRef, what: &str, id: &str) -> NodeRef {
    NodeRef::new(
        ses_ports::spaces::PAGE_ITEM.id,
        hash(&[b"ses.page/v1", &calc.id.to_le_bytes(), what.as_bytes(), id.as_bytes()]),
    )
}

fn num(x: f64) -> String {
    if !x.is_finite() {
        return "∞".into();
    }
    let a = x.abs();
    if a != 0.0 && (a >= 1e6 || a < 1e-3) {
        format!("{x:.3e}")
    } else if a >= 100.0 {
        format!("{x:.0}")
    } else if a >= 1.0 {
        format!("{x:.3}").trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        format!("{x:.4}").trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// A calc's page as the node editor draws it inside the calc's card:
/// pods in the calc, values and compute nodes in their pods, wires for
/// what feeds and what is made, and links from compute nodes to the code
/// provisions they cite or are (ADR 0100). Nothing here is stored.
pub fn page_part(dto: &crate::dto::PageDto) -> GraphPart {
    use ses_calc::page::ValueRole;
    use ses_codes::page_check::Against;
    use ses_ports::{Edge, EdgeId, Endpoint};

    let calc = dto.calc;
    let page = &dto.page;
    let depth = page.depths();
    let mut part = GraphPart::default();
    let edge = |kind: &str, a: (&str, NodeRef), b: (&str, NodeRef)| {
        let id = EdgeId(hash(&[
            b"ses.page.edge/v1",
            kind.as_bytes(),
            &a.1.id.to_le_bytes(),
            &b.1.id.to_le_bytes(),
        ]));
        Edge {
            id,
            kind: kind.into(),
            endpoints: vec![Endpoint::new(a.0, a.1), Endpoint::new(b.0, b.1)],
            attrs: Default::default(),
        }
    };
    let step = |d: i64| AxisValue::rank(d, format!("Step {d}"));
    for pod in &page.pods {
        let n = page_item(calc, "pod", &pod.id);
        part.nodes.insert(n, NodeInfo { subtitle: "Part of the page".into(), ..NodeInfo::new(&pod.title, SUITE) });
        part.nests.push((n, calc));
    }
    for v in &page.values {
        let n = page_item(calc, "value", &v.id);
        let title = format!("{} = {} {}", v.symbol, num(v.value), v.unit).trim_end().to_string();
        let mut info = NodeInfo {
            subtitle: if v.note.is_empty() { v.label.clone() } else { format!("{} ({})", v.label, v.note) },
            ..NodeInfo::new(title, SUITE)
        }
        .axis(axes::FLOW_ORDER, step(depth.get(&v.id).copied().unwrap_or(0)))
        .fact("Value", format!("{} {}", v.value, v.unit));
        if let Some(run) = &dto.run {
            match run.differs.get(&v.id) {
                Some(Some(x)) => info = info.fact("Running the graph gives", num(*x)).badge("Run differs", Tone::Bad),
                Some(None) => info = info.fact("Running the graph gives", "nothing (a node upstream did not run)"),
                None => {}
            }
        }
        info = match v.role {
            ValueRole::Input => info.badge("Input", Tone::Neutral),
            ValueRole::Worked => info,
            ValueRole::Result => {
                let ok = v.value <= 1.0 + 1e-9;
                info.badge(if ok { "OK" } else { "Over" }, if ok { Tone::Good } else { Tone::Bad })
            }
        };
        part.nodes.insert(n, info);
        part.nests.push((n, page_item(calc, "pod", &v.pod)));
    }
    let mut provisions = BTreeSet::new();
    for c in &page.computes {
        let n = page_item(calc, "compute", &c.id);
        let checks: Vec<_> = dto.checks.iter().filter(|a| a.compute == c.id).collect();
        let mut info = NodeInfo {
            subtitle: c.printed().unwrap_or_else(|| "Sealed: more than one formula".into()),
            ..NodeInfo::new(&c.name, SUITE)
        }
        .axis(axes::FLOW_ORDER, step(depth.get(&format!("@{}", c.id)).copied().unwrap_or(1)));
        if let Some(why) = &c.sealed {
            info = info.fact("What it does", why.clone());
        }
        for u in &c.uses {
            info = info.fact("Also uses", u.clone());
        }
        let failed = dto.run.as_ref().and_then(|r| r.failed.get(&c.id));
        if let Some(why) = failed {
            info = info.fact("Did not run", why.clone());
        }
        let ran = dto.run.as_ref().is_some_and(|r| r.waves.iter().any(|w| w.contains(&c.id))) && failed.is_none();
        for code in &c.cites {
            info = info.fact("Cites", code.label());
        }
        for a in &checks {
            let what = match &a.against {
                Against::Own { .. } => "Own formula".to_string(),
                Against::Library { code, .. } => code.label(),
            };
            let said = match a.recomputed {
                Some(x) if a.agrees => format!("agrees ({})", num(x)),
                _ => format!("differs: {}", a.note),
            };
            info = info.fact(format!("Checked against {what}"), said);
        }
        info = if checks.iter().any(|a| !a.agrees) {
            info.badge("Differs", Tone::Bad)
        } else if let Some(code) = checks.iter().find_map(|a| match &a.against {
            Against::Library { code, .. } => Some(code),
            _ => None,
        }) {
            info.badge(&format!("Agrees with {}", code.loc), Tone::Good)
        } else if !checks.is_empty() {
            info.badge("Formula checks", Tone::Good)
        } else if ran {
            info.badge("Rust inside, runs", Tone::Good)
        } else {
            info.badge("Sealed", Tone::Neutral)
        };
        if failed.is_some() {
            info = info.badge("Did not run", Tone::Bad);
        }
        part.nodes.insert(n, info);
        part.nests.push((n, page_item(calc, "pod", &c.pod)));
        for r in &c.reads {
            part.links.push(edge(kinds::PAGE_FEEDS, ("value", page_item(calc, "value", r)), ("compute", n)));
        }
        for m in &c.makes {
            part.links.push(edge(kinds::PAGE_MAKES, ("compute", n), ("value", page_item(calc, "value", m))));
        }
        for (axis, text) in &c.keys {
            let key = ses_codes::ids::node(&format!("k:{axis}/{text}"));
            part.nodes.entry(key).or_insert_with(|| NodeInfo {
                subtitle: if axis == "species" { "Species: look inside for the material".into() } else { format!("Table key ({axis})") },
                ..NodeInfo::new(text.clone(), SUITE)
            });
            part.links.push(edge(kinds::PAGE_KEYS, ("compute", n), ("key", key)));
        }
        for code in &c.cites {
            let prov = ses_codes::ids::provision(&code.edition, &code.loc);
            provisions.insert((prov, code.label()));
            let kind = if c.implements.as_ref() == Some(code) { kinds::PAGE_IS } else { kinds::PAGE_CITES };
            part.links.push(edge(kind, ("compute", n), ("provision", prov)));
        }
    }
    for (prov, label) in provisions {
        part.nodes.entry(prov).or_insert_with(|| NodeInfo {
            subtitle: "Code provision".into(),
            ..NodeInfo::new(label, SUITE)
        });
    }
    part
}
