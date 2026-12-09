//! Design records (ADR 0027, ADR 0028): parts and groups made from
//! scratch.
//!
//! A design is one node (space `design`, found by project, linked by
//! `draft.design_of`). Each part and each group (element, assembly or
//! system, all in space `design_element`) is its own node, found by
//! design, linked by `draft.in_design`. A part's record holds its body,
//! holes and repeat only; a group's its name, kind, level and repeat.
//! Where a part sits is one `draft.sits_on` edge to the part it is related
//! to, and which group a part or group is in is one `draft.member_of` edge
//! (roles `member`, `group`): relationships are links, not fields.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_ports::{
    Edge, Endpoint, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};
use ses_units::System;

use super::DraftService;
use super::store::{self, Ref, Stored, r};
use crate::design::{Design, Face, Group, Part, Place, RelKind, Relate, Source, Value};
use crate::dto::*;
use crate::kinds;

#[derive(Serialize, Deserialize, Clone)]
struct DesignRec {
    /// Indexed: designs are found by project.
    project: NodeRef,
    name: String,
    units: System,
    #[serde(default)]
    values: Vec<Value>,
    revision: u32,
    #[serde(default)]
    updated_by: Option<NodeRef>,
    #[serde(default)]
    created_at: i64,
    #[serde(default)]
    updated_at: i64,
}

/// A part without its relationships (those are edges).
#[derive(Serialize, Deserialize, Clone)]
struct PartRec {
    /// Indexed: parts are found by design.
    design: NodeRef,
    #[serde(flatten)]
    part: Part,
    order: u32,
}

/// A group without the group it is in (that is an edge).
#[derive(Serialize, Deserialize, Clone)]
struct GroupRec {
    /// Indexed: groups are found by design.
    design: NodeRef,
    #[serde(flatten)]
    group: Group,
    order: u32,
}

const DESIGN_OF: Ref = r("project", kinds::DESIGN_OF, "design", "project", false);
const IN_DESIGN: Ref = r("design", kinds::IN_DESIGN, "node", "design", false);

impl Stored for DesignRec {
    const SPACE: ses_ports::SpaceDecl = spaces::DESIGN;
    const REFS: &'static [Ref] = &[DESIGN_OF, store::UPDATED_BY];
}
impl Stored for PartRec {
    const SPACE: ses_ports::SpaceDecl = spaces::DESIGN_PART;
    const REFS: &'static [Ref] = &[IN_DESIGN];
}
impl Stored for GroupRec {
    const SPACE: ses_ports::SpaceDecl = spaces::DESIGN_ELEMENT;
    const REFS: &'static [Ref] = &[IN_DESIGN];
}

fn member_edge(member: NodeRef, group: NodeRef) -> NewEdge {
    NewEdge::new(
        kinds::MEMBER_OF,
        vec![
            Endpoint::new("member", member),
            Endpoint::new("group", group),
        ],
    )
}

/// The group end of a `draft.member_of` edge whose member is `n` (designs
/// saved before ADR 0028 used roles `part` and `element`).
fn group_of(e: &Edge, n: NodeRef) -> Option<NodeRef> {
    let member = e.role("member").or_else(|| e.role("part"))?;
    (member == n).then(|| e.role("group").or_else(|| e.role("element")))?
}

fn bad(e: impl Into<String>) -> SesError {
    SesError::Invalid(e.into())
}

fn source_name(s: Source) -> &'static str {
    match s {
        Source::Drawn => "drawn",
        Source::Typed => "typed",
        Source::Ai => "ai",
    }
}

fn source_of(s: &str) -> Source {
    match s {
        "typed" => Source::Typed,
        "ai" => Source::Ai,
        _ => Source::Drawn,
    }
}

fn sits_on_edge(placed: NodeRef, on: NodeRef, pl: &Place) -> NewEdge {
    let mut e = NewEdge::new(
        kinds::SITS_ON,
        vec![Endpoint::new("placed", placed), Endpoint::new("on", on)],
    )
    .attr("face", pl.face.name())
    .attr("at", format!("{}|{}", pl.at[0], pl.at[1]))
    .attr("turn", pl.turn.to_string())
    .attr("source", source_name(pl.source));
    if !pl.gap.trim().is_empty() {
        e = e.attr("gap", pl.gap.clone());
    }
    if pl.flip {
        e = e.attr("flip", "1");
    }
    if pl.locked {
        e = e.attr("locked", "1");
    }
    e
}

fn relates_edge(part: NodeRef, to: NodeRef, r: &Relate, order: usize) -> NewEdge {
    let mut e = NewEdge::new(
        kinds::RELATES,
        vec![Endpoint::new("part", part), Endpoint::new("to", to)],
    )
    .attr("kind", r.kind.name())
    .attr("own", r.own.name())
    .attr("face", r.face.name())
    .attr("order", format!("{order:03}"))
    .attr("source", source_name(r.source));
    if !r.offset.trim().is_empty() {
        e = e.attr("offset", r.offset.clone());
    }
    if r.locked {
        e = e.attr("locked", "1");
    }
    e
}

fn relate_of(e: &Edge, to: String) -> Option<Relate> {
    Some(Relate {
        kind: RelKind::from_name(e.attr("kind")?)?,
        own: Face::from_name(e.attr("own")?)?,
        to,
        face: Face::from_name(e.attr("face")?)?,
        offset: e.attr("offset").unwrap_or("").to_string(),
        locked: e.attr("locked") == Some("1"),
        source: source_of(e.attr("source").unwrap_or("")),
    })
}

fn place_of(e: &Edge, on: String) -> Option<Place> {
    let (u, v) = e.attr("at").unwrap_or("|").split_once('|')?;
    Some(Place {
        on,
        face: Face::from_name(e.attr("face")?)?,
        at: [u.to_string(), v.to_string()],
        gap: e.attr("gap").unwrap_or("").to_string(),
        turn: e.attr("turn").and_then(|t| t.parse().ok()).unwrap_or(0),
        flip: e.attr("flip") == Some("1"),
        locked: e.attr("locked") == Some("1"),
        source: source_of(e.attr("source").unwrap_or("")),
    })
}

/// Ids are names people see and formulas may use: no spaces, no dots.
fn clean_id(id: &mut String, what: &str, seen: &mut BTreeSet<String>) -> SesResult<()> {
    *id = id.trim().to_string();
    if id.is_empty() || id.contains(char::is_whitespace) || id.contains(['.', '@', '|']) {
        return Err(bad(format!(
            "\"{id}\" cannot be a {what} id (no spaces, dots, @ or |)"
        )));
    }
    if !seen.insert(id.clone()) {
        return Err(bad(format!("Id {id} is used twice")));
    }
    Ok(())
}

impl DraftService {
    fn load_design(&self, id: NodeRef) -> SesResult<DesignRec> {
        if id.space != spaces::DESIGN.id {
            return Err(bad("That is not a design"));
        }
        store::read::<DesignRec>(self.graph.as_ref(), id)?
            .ok_or_else(|| SesError::NotFound("Design not found".into()))
    }

    fn design_parts(&self, id: NodeRef) -> SesResult<Vec<(NodeRef, PartRec)>> {
        let mut out = store::under::<PartRec>(self.graph.as_ref(), id, &IN_DESIGN)?;
        out.sort_by_key(|(_, r)| r.order);
        Ok(out)
    }

    fn design_groups(&self, id: NodeRef) -> SesResult<Vec<(NodeRef, GroupRec)>> {
        let mut out = store::under::<GroupRec>(self.graph.as_ref(), id, &IN_DESIGN)?;
        out.sort_by_key(|(_, r)| r.order);
        Ok(out)
    }

    fn read_design(&self, id: NodeRef, rec: &DesignRec) -> SesResult<Design> {
        let parts = self.design_parts(id)?;
        let groups = self.design_groups(id)?;
        let part_id: BTreeMap<NodeRef, String> =
            parts.iter().map(|(n, r)| (*n, r.part.id.clone())).collect();
        let group_id: BTreeMap<NodeRef, String> = groups
            .iter()
            .map(|(n, r)| (*n, r.group.id.clone()))
            .collect();
        let up = |n: &NodeRef| -> SesResult<Option<String>> {
            for e in self.graph.edges_at(n, Some(kinds::MEMBER_OF))? {
                if let Some(g) = group_of(&e, *n).and_then(|g| group_id.get(&g)) {
                    return Ok(Some(g.clone()));
                }
            }
            Ok(None)
        };
        let mut out = Vec::new();
        for (n, r) in &parts {
            let mut part = r.part.clone();
            part.place = None;
            for e in self.graph.edges_at(n, Some(kinds::SITS_ON))? {
                if e.role("placed") == Some(*n)
                    && let Some(on) = e.role("on").and_then(|t| part_id.get(&t))
                {
                    part.place = place_of(&e, on.clone());
                }
            }
            part.group = up(n)?;
            let mut rels: Vec<(String, Relate)> = Vec::new();
            for e in self.graph.edges_at(n, Some(kinds::RELATES))? {
                if e.role("part") == Some(*n)
                    && let Some(r) = e
                        .role("to")
                        .and_then(|t| part_id.get(&t))
                        .and_then(|to| relate_of(&e, to.clone()))
                {
                    rels.push((e.attr("order").unwrap_or("").to_string(), r));
                }
            }
            rels.sort_by(|a, b| a.0.cmp(&b.0));
            part.rels = rels.into_iter().map(|(_, r)| r).collect();
            out.push(part);
        }
        let mut gs = Vec::new();
        for (n, r) in &groups {
            let mut g = r.group.clone();
            g.parent = up(n)?;
            gs.push(g);
        }
        Ok(Design {
            name: rec.name.clone(),
            units: rec.units,
            values: rec.values.clone(),
            groups: gs,
            parts: out,
        })
    }

    fn design_dto(&self, p: &Principal, id: NodeRef, rec: DesignRec) -> SesResult<DesignDto> {
        let a = self.access(p, rec.project)?;
        Ok(DesignDto {
            id,
            project: rec.project,
            design: self.read_design(id, &rec)?,
            revision: rec.revision,
            updated_at: rec.updated_at,
            can_edit: Self::can_edit(p, a),
        })
    }

    pub fn list_designs(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<DesignSummary>> {
        self.access(p, project)?;
        let mut out = Vec::new();
        for (n, r) in store::under::<DesignRec>(self.graph.as_ref(), project, &DESIGN_OF)? {
            out.push(DesignSummary {
                id: n,
                name: r.name.clone(),
                parts: self.design_parts(n)?.len(),
                revision: r.revision,
                updated_at: r.updated_at,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    pub fn create_design(
        &self,
        p: &Principal,
        project: NodeRef,
        body: NewDesign,
    ) -> SesResult<DesignDto> {
        self.edit_access(p, project)?;
        let name = body.name.trim();
        let name = if name.is_empty() { "New design" } else { name };
        let _guard = self.graph.command();
        let id = self.graph.alloc_node(spaces::DESIGN)?;
        let now = now_ms();
        let rec = DesignRec {
            project,
            name: name.to_string(),
            units: if body.metric {
                System::Metric
            } else {
                System::Imperial
            },
            values: vec![],
            revision: 1,
            updated_by: Some(p.person),
            created_at: now,
            updated_at: now,
        };
        self.graph.apply(vec![
            store::put(id, &rec)?,
            Op::Link(store::edge(&store::UPDATED_BY, id, p.person)),
            Op::Link(NewEdge::new(
                kinds::DESIGN_OF,
                vec![
                    Endpoint::new("design", id),
                    Endpoint::new("project", project),
                ],
            )),
        ])?;
        self.note(project, p, &format!("Started design {name}"));
        self.design_dto(p, id, rec)
    }

    pub fn get_design(&self, p: &Principal, id: NodeRef) -> SesResult<DesignDto> {
        let rec = self.load_design(id)?;
        self.design_dto(p, id, rec)
    }

    /// Replace the design with `body.design` (the save path sends the
    /// whole document). Incomplete designs save; what cannot be placed is
    /// flagged when it is solved.
    pub fn save_design(
        &self,
        p: &Principal,
        id: NodeRef,
        body: SaveDesign,
    ) -> SesResult<DesignDto> {
        let _guard = self.graph.command();
        let mut rec = self.load_design(id)?;
        self.edit_access(p, rec.project)?;
        if body.revision != rec.revision {
            return Err(SesError::Conflict(format!(
                "Someone saved this design since you opened it (revision {} is newer than {}). Reload to see their changes.",
                rec.revision, body.revision
            )));
        }
        let mut d = body.design;
        let mut seen = BTreeSet::new();
        for g in &mut d.groups {
            clean_id(&mut g.id, g.level.name(), &mut seen)?;
        }
        for part in &mut d.parts {
            clean_id(&mut part.id, "part", &mut seen)?;
        }
        let mut names = BTreeSet::new();
        for v in &mut d.values {
            v.name = v.name.trim().to_string();
            if v.name.is_empty() || !names.insert(v.name.clone()) {
                return Err(bad(format!(
                    "Value name \"{}\" is empty or used twice",
                    v.name
                )));
            }
        }
        for part in &d.parts {
            if let Some(pl) = &part.place {
                if pl.on == part.id {
                    return Err(bad(format!("{} cannot sit on itself", part.id)));
                }
                if d.part(&pl.on).is_none() {
                    return Err(bad(format!(
                        "{} sits on {}, which is not a part",
                        part.id, pl.on
                    )));
                }
            }
            for r in &part.rels {
                if r.to == part.id || d.part(&r.to).is_none() {
                    return Err(bad(format!(
                        "{} relates to {}, which is not another part",
                        part.id, r.to
                    )));
                }
            }
            if let Some(g) = &part.group
                && d.group_at(g).is_none()
            {
                return Err(bad(format!("{} is in {g}, which is not a group", part.id)));
            }
        }
        for g in &d.groups {
            if let Some(p) = &g.parent {
                match d.group_at(p) {
                    Some(k) if d.groups[k].level > g.level => {}
                    Some(_) => {
                        return Err(bad(format!(
                            "{} (an {}) cannot go into {p}, which is not bigger",
                            g.id,
                            g.level.name()
                        )));
                    }
                    None => return Err(bad(format!("{} is in {p}, which is not a group", g.id))),
                }
            }
            if let Some(r) = &g.repeat
                && r.count == 0
            {
                return Err(bad(format!("{} repeats 0 times", g.id)));
            }
        }

        let old_parts = self.design_parts(id)?;
        let old_groups = self.design_groups(id)?;
        let mut ops = Vec::new();
        let mut unlinked = BTreeSet::new();
        for n in old_parts
            .iter()
            .map(|(n, _)| n)
            .chain(old_groups.iter().map(|(n, _)| n))
        {
            for kind in [
                kinds::SITS_ON,
                kinds::MEMBER_OF,
                kinds::IN_DESIGN,
                kinds::RELATES,
            ] {
                for e in self.graph.edges_at(n, Some(kind))? {
                    if unlinked.insert(e.id) {
                        ops.push(Op::Unlink(e.id));
                    }
                }
            }
        }
        // Groups and parts keep their nodes by id.
        let mut group_of = BTreeMap::new();
        for g in &d.groups {
            let n = match old_groups.iter().find(|(_, r)| r.group.id == g.id) {
                Some((n, _)) => *n,
                None => self.graph.alloc_node(spaces::DESIGN_ELEMENT)?,
            };
            group_of.insert(g.id.clone(), n);
        }
        for (k, g) in d.groups.iter().enumerate() {
            let n = group_of[&g.id];
            let mut bare = g.clone();
            bare.parent = None;
            ops.push(store::put(
                n,
                &GroupRec {
                    design: id,
                    group: bare,
                    order: k as u32,
                },
            )?);
            if let Some(p) = &g.parent {
                ops.push(Op::Link(member_edge(n, group_of[p])));
            }
            ops.push(Op::Link(
                NewEdge::new(
                    kinds::IN_DESIGN,
                    vec![Endpoint::new("node", n), Endpoint::new("design", id)],
                )
                .attr("order", format!("{k:05}")),
            ));
        }
        let mut part_of = BTreeMap::new();
        for part in &d.parts {
            let n = match old_parts.iter().find(|(_, r)| r.part.id == part.id) {
                Some((n, _)) => *n,
                None => self.graph.alloc_node(spaces::DESIGN_PART)?,
            };
            part_of.insert(part.id.clone(), n);
        }
        for (k, part) in d.parts.iter().enumerate() {
            let n = part_of[&part.id];
            let mut bare = part.clone();
            bare.place = None;
            bare.group = None;
            bare.rels = vec![];
            ops.push(store::put(
                n,
                &PartRec {
                    design: id,
                    part: bare,
                    order: k as u32,
                },
            )?);
            ops.push(Op::Link(
                NewEdge::new(
                    kinds::IN_DESIGN,
                    vec![Endpoint::new("node", n), Endpoint::new("design", id)],
                )
                .attr("order", format!("{k:05}")),
            ));
            if let Some(pl) = &part.place {
                ops.push(Op::Link(sits_on_edge(n, part_of[&pl.on], pl)));
            }
            if let Some(g) = &part.group {
                ops.push(Op::Link(member_edge(n, group_of[g])));
            }
            for (k, r) in part.rels.iter().enumerate() {
                ops.push(Op::Link(relates_edge(n, part_of[&r.to], r, k)));
            }
        }
        for (n, r) in &old_parts {
            if !part_of.contains_key(&r.part.id) {
                ops.push(Op::Delete { node: *n });
            }
        }
        for (n, r) in &old_groups {
            if !group_of.contains_key(&r.group.id) {
                ops.push(Op::Delete { node: *n });
            }
        }
        let name = d.name.trim();
        if !name.is_empty() {
            rec.name = name.to_string();
        }
        rec.units = d.units;
        rec.values = d.values.clone();
        rec.revision += 1;
        rec.updated_by = Some(p.person);
        rec.updated_at = now_ms();
        ops.push(store::put(id, &rec)?);
        store::set(self.graph.as_ref(), &store::UPDATED_BY, id, Some(p.person), &mut ops)?;
        self.graph.apply(ops)?;
        self.changes
            .changed(&crate::keys::design(id), rec.revision as u64);
        self.design_dto(p, id, rec)
    }

    pub fn delete_design(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        let _guard = self.graph.command();
        let rec = self.load_design(id)?;
        self.edit_access(p, rec.project)?;
        let mut ops = Vec::new();
        let mut unlinked = BTreeSet::new();
        let nodes: Vec<NodeRef> = self
            .design_parts(id)?
            .into_iter()
            .map(|(n, _)| n)
            .chain(self.design_groups(id)?.into_iter().map(|(n, _)| n))
            .collect();
        for n in nodes.iter().chain([&id]) {
            for e in self.graph.edges_at(n, None)? {
                if unlinked.insert(e.id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
        }
        for n in nodes {
            ops.push(Op::Delete { node: n });
        }
        ops.push(Op::Delete { node: id });
        self.graph.apply(ops)?;
        self.note(rec.project, p, &format!("Removed design {}", rec.name));
        Ok(())
    }
}

pub(super) fn legacy_converters() -> Vec<ses_ports::migrate::Converter> {
    use super::legacy::of;
    vec![of::<DesignRec>(), of::<PartRec>(), of::<GroupRec>()]
}
