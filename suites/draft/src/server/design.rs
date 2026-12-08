//! Design records (ADR 0027): parts and elements made from scratch.
//!
//! A design is one node (space `design`, found by project, linked by
//! `draft.design_of`). Each part and element is its own node (spaces
//! `design_part`, `design_element`, found by design, linked by
//! `draft.in_design`). A part's record holds its body and holes only.
//! Where it sits is one `draft.sits_on` edge to the part it is related to,
//! and which element it is in is one `draft.member_of` edge: relationships
//! are links, not fields.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ses_ports::{
    Edge, Endpoint, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult, now_ms, spaces,
};
use ses_units::System;

use super::DraftService;
use crate::design::{Design, Element, Face, Part, Place, Source, Value};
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

#[derive(Serialize, Deserialize, Clone)]
struct ElementRec {
    /// Indexed: elements are found by design.
    design: NodeRef,
    #[serde(flatten)]
    element: Element,
    order: u32,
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
        self.graph
            .get_json(&id)?
            .ok_or_else(|| SesError::NotFound("Design not found".into()))
    }

    fn design_parts(&self, id: NodeRef) -> SesResult<Vec<(NodeRef, PartRec)>> {
        let mut out = Vec::new();
        for n in self
            .graph
            .find(spaces::DESIGN_PART, "design", &id.to_string())?
        {
            if let Some(r) = self.graph.get_json::<PartRec>(&n)?
                && r.design == id
            {
                out.push((n, r));
            }
        }
        out.sort_by_key(|(_, r)| r.order);
        Ok(out)
    }

    fn design_elements(&self, id: NodeRef) -> SesResult<Vec<(NodeRef, ElementRec)>> {
        let mut out = Vec::new();
        for n in self
            .graph
            .find(spaces::DESIGN_ELEMENT, "design", &id.to_string())?
        {
            if let Some(r) = self.graph.get_json::<ElementRec>(&n)?
                && r.design == id
            {
                out.push((n, r));
            }
        }
        out.sort_by_key(|(_, r)| r.order);
        Ok(out)
    }

    fn read_design(&self, id: NodeRef, rec: &DesignRec) -> SesResult<Design> {
        let parts = self.design_parts(id)?;
        let elements = self.design_elements(id)?;
        let part_id: BTreeMap<NodeRef, String> =
            parts.iter().map(|(n, r)| (*n, r.part.id.clone())).collect();
        let element_id: BTreeMap<NodeRef, String> = elements
            .iter()
            .map(|(n, r)| (*n, r.element.id.clone()))
            .collect();
        let mut out = Vec::new();
        for (n, r) in &parts {
            let mut part = r.part.clone();
            part.place = None;
            part.element = None;
            for e in self.graph.edges_at(n, Some(kinds::SITS_ON))? {
                if e.role("placed") == Some(*n)
                    && let Some(on) = e.role("on").and_then(|t| part_id.get(&t))
                {
                    part.place = place_of(&e, on.clone());
                }
            }
            for e in self.graph.edges_at(n, Some(kinds::MEMBER_OF))? {
                if let Some(el) = e.role("element").and_then(|t| element_id.get(&t)) {
                    part.element = Some(el.clone());
                }
            }
            out.push(part);
        }
        Ok(Design {
            name: rec.name.clone(),
            units: rec.units,
            values: rec.values.clone(),
            elements: elements.into_iter().map(|(_, r)| r.element).collect(),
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
        for n in self
            .graph
            .find(spaces::DESIGN, "project", &project.to_string())?
        {
            if let Some(r) = self.graph.get_json::<DesignRec>(&n)?
                && r.project == project
            {
                out.push(DesignSummary {
                    id: n,
                    name: r.name.clone(),
                    parts: self.design_parts(n)?.len(),
                    revision: r.revision,
                    updated_at: r.updated_at,
                });
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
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
            Op::put_json(id, &rec)?,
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
        for e in &mut d.elements {
            clean_id(&mut e.id, "element", &mut seen)?;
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
            if let Some(e) = &part.element
                && !d.elements.iter().any(|x| &x.id == e)
            {
                return Err(bad(format!(
                    "{} is in {e}, which is not an element",
                    part.id
                )));
            }
        }

        let old_parts = self.design_parts(id)?;
        let old_elements = self.design_elements(id)?;
        let mut ops = Vec::new();
        let mut unlinked = BTreeSet::new();
        for n in old_parts
            .iter()
            .map(|(n, _)| n)
            .chain(old_elements.iter().map(|(n, _)| n))
        {
            for kind in [kinds::SITS_ON, kinds::MEMBER_OF, kinds::IN_DESIGN] {
                for e in self.graph.edges_at(n, Some(kind))? {
                    if unlinked.insert(e.id) {
                        ops.push(Op::Unlink(e.id));
                    }
                }
            }
        }
        // Elements and parts keep their nodes by id.
        let mut element_of = BTreeMap::new();
        for (k, e) in d.elements.iter().enumerate() {
            let n = match old_elements.iter().find(|(_, r)| r.element.id == e.id) {
                Some((n, _)) => *n,
                None => self.graph.alloc_node(spaces::DESIGN_ELEMENT)?,
            };
            element_of.insert(e.id.clone(), n);
            ops.push(Op::put_json(
                n,
                &ElementRec {
                    design: id,
                    element: e.clone(),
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
            bare.element = None;
            ops.push(Op::put_json(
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
            if let Some(e) = &part.element {
                ops.push(Op::Link(NewEdge::new(
                    kinds::MEMBER_OF,
                    vec![
                        Endpoint::new("part", n),
                        Endpoint::new("element", element_of[e]),
                    ],
                )));
            }
        }
        for (n, r) in &old_parts {
            if !part_of.contains_key(&r.part.id) {
                ops.push(Op::Delete { node: *n });
            }
        }
        for (n, r) in &old_elements {
            if !element_of.contains_key(&r.element.id) {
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
        ops.push(Op::put_json(id, &rec)?);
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
            .chain(self.design_elements(id)?.into_iter().map(|(n, _)| n))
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
