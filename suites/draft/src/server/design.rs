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
use ses_ports::{Edge, NodeRef, Principal, SesError, SesResult, now_ms, spaces};
use ses_units::System;

use ses_system::{Level, Model, Thing, ThingId};
use ses_system_store::{Saved, Store, kinds as system_kinds};

use super::DraftService;
use super::store::{self, Ref, Stored, r};
use crate::design::{Design, Face, Group, Part, Place, RelKind, Relate, Source, Value, things};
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

/// The kind of the root thing made for a project that has none yet.
pub(super) const PROJECT_ROOT: &str = "project";
/// Properties the server keeps on a design's thing.
const REVISION: &str = "revision";
const CREATED_AT: &str = "created_at";
const UPDATED_AT: &str = "updated_at";
/// The design node (before step 4) this thing was copied from.
const MOVED_FROM: &str = "moved_from";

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

/// The group end of a `draft.member_of` edge whose member is `n` (designs
/// saved before ADR 0028 used roles `part` and `element`).
fn group_of(e: &Edge, n: NodeRef) -> Option<NodeRef> {
    let member = e.role("member").or_else(|| e.role("part"))?;
    (member == n).then(|| e.role("group").or_else(|| e.role("element")))?
}

fn bad(e: impl Into<String>) -> SesError {
    SesError::Invalid(e.into())
}

fn source_of(s: &str) -> Source {
    match s {
        "typed" => Source::Typed,
        "ai" => Source::Ai,
        _ => Source::Drawn,
    }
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

    // --- designs as things (system-core plan, step 4) ------------------------

    pub(super) fn system(&self) -> Store<'_> {
        Store::trusted(self.graph.as_ref())
    }

    /// The project a thing belongs to.
    fn project_of_thing(&self, id: NodeRef) -> SesResult<NodeRef> {
        for e in self.graph.edges_at(&id, Some(system_kinds::HAS))? {
            if e.role("thing") == Some(id)
                && let Some(project) = e.role("project")
            {
                return Ok(project);
            }
        }
        Err(SesError::NotFound("Design not found".into()))
    }

    /// The project, the design's thing and the project's system. A design
    /// node from before step 4 opens the thing it was moved to.
    pub(super) fn open_design(&self, p: &Principal, id: NodeRef) -> SesResult<(NodeRef, ThingId, Saved)> {
        let (project, moved) = if id.space == spaces::DESIGN.id {
            (self.load_design(id)?.project, Some(id.to_string()))
        } else if id.space == spaces::SYSTEM_THING.id {
            (self.project_of_thing(id)?, None)
        } else {
            return Err(bad("That is not a design"));
        };
        self.access(p, project)?;
        let saved = self.system().load(p, project)?;
        let thing = saved
            .model
            .things
            .iter()
            .find(|t| {
                t.kind.as_str() == things::KIND
                    && match &moved {
                        Some(old) => t.props.get(MOVED_FROM) == Some(old),
                        None => t.id.as_str() == id.to_string(),
                    }
            })
            .map(|t| t.id.clone())
            .ok_or_else(|| SesError::NotFound("Design not found".into()))?;
        Ok((project, thing, saved))
    }

    fn design_dto(
        &self,
        p: &Principal,
        project: NodeRef,
        thing: &ThingId,
        saved: &Saved,
    ) -> SesResult<DesignDto> {
        let a = self.access(p, project)?;
        let top = saved
            .model
            .get(thing)
            .ok_or_else(|| SesError::NotFound("Design not found".into()))?;
        Ok(DesignDto {
            id: node_of(thing)?,
            project,
            design: things::from_things(thing, &saved.model).map_err(SesError::Internal)?,
            revision: revision_of(top),
            updated_at: stamp(top, UPDATED_AT),
            can_edit: Self::can_edit(p, a),
        })
    }

    pub fn list_designs(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<DesignSummary>> {
        self.access(p, project)?;
        let saved = self.system().load(p, project)?;
        let model = &saved.model;
        let mut out = Vec::new();
        for t in model
            .things
            .iter()
            .filter(|t| t.kind.as_str() == things::KIND)
        {
            out.push(DesignSummary {
                id: node_of(&t.id)?,
                name: t.name.clone(),
                parts: model
                    .things
                    .iter()
                    .filter(|x| x.level == Level::Part && model.within(&x.id, &t.id))
                    .count(),
                revision: revision_of(t),
                updated_at: stamp(t, UPDATED_AT),
                in_model: t.place.is_some(),
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    /// Put `design` into `project`'s system as the thing `id` (a new one
    /// when `id` is `None`), from a fresh load, and save. Another design
    /// saved at the same moment moves the system's revision; that is
    /// retried, not shown to the person, unless it was this design.
    fn write_design(
        &self,
        p: &Principal,
        project: NodeRef,
        id: Option<&ThingId>,
        revision: Option<u32>,
        design: &Design,
        stamps: &[(&str, String)],
    ) -> SesResult<(ThingId, Saved)> {
        let mut tries = 0;
        loop {
            tries += 1;
            let saved = self.system().load(p, project)?;
            let mut model = saved.model.clone();
            let mut root = saved.root.clone();
            if root.is_none() {
                let mut top = Thing::new("new:project", PROJECT_ROOT, Level::System);
                top.body = ses_system::Body::new_box(
                    ses_units::Length::ZERO,
                    ses_units::Length::ZERO,
                    ses_units::Length::ZERO,
                );
                model.things.push(top);
                root = Some(ThingId::new("new:project"));
            }
            let root = root.expect("made above");
            let mut was = None;
            let (me, keep, mut top_props) = match id {
                Some(id) => {
                    let top = model
                        .get(id)
                        .ok_or_else(|| SesError::NotFound("Design not found".into()))?;
                    let now = revision_of(top);
                    if let Some(sent) = revision
                        && sent != now
                    {
                        return Err(SesError::Conflict(format!(
                            "Someone saved this design since you opened it (revision {now} is newer than {sent}). Reload to see their changes."
                        )));
                    }
                    let keep = things::marks(id, &model);
                    let props = top.props.clone();
                    was = Some(top.clone());
                    model
                        .things
                        .retain(|t| !(model_within(&saved.model, &t.id, id)));
                    (id.clone(), keep, props)
                }
                None => (ThingId::new("new:design"), BTreeMap::new(), BTreeMap::new()),
            };
            let mut fresh = things::to_things(design, &me, Some(&root), &keep);
            for (key, value) in stamps {
                top_props.insert(key.to_string(), value.clone());
            }
            // What the model says of it is not the design's to change.
            for (key, v) in top_props.iter().filter(|(k, _)| *k != "units" && !k.starts_with("value.")) {
                fresh[0].props.insert(key.clone(), v.clone());
            }
            if let Some(was) = was.filter(|t| t.place.is_some()) {
                let top = &mut fresh[0];
                (top.parent, top.place, top.rels, top.body) = (was.parent, was.place, was.rels, was.body);
                super::built::fit(top, &design.scene(&design.solve()));
            }
            let at = model.things.len();
            model.things.extend(fresh);
            match self.system().save(
                p,
                project,
                saved.revision,
                Some(&root),
                &model,
                &saved.flows,
            ) {
                Ok(done) => {
                    let id = done.model.things[at].id.clone();
                    return Ok((id, done));
                }
                Err(SesError::Conflict(_)) if tries < 4 => continue,
                Err(e) => return Err(e),
            }
        }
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
        let design = Design {
            name: name.to_string(),
            units: if body.metric {
                System::Metric
            } else {
                System::Imperial
            },
            ..Design::default()
        };
        let now = now_ms().to_string();
        let (id, saved) = self.write_design(
            p,
            project,
            None,
            None,
            &design,
            &[
                (REVISION, "1".into()),
                (CREATED_AT, now.clone()),
                (UPDATED_AT, now),
            ],
        )?;
        self.note(project, p, &format!("Started design {name}"));
        self.design_dto(p, project, &id, &saved)
    }

    pub fn get_design(&self, p: &Principal, id: NodeRef) -> SesResult<DesignDto> {
        let (project, thing, saved) = self.open_design(p, id)?;
        self.design_dto(p, project, &thing, &saved)
    }

    /// Replace the design with `body.design` (the save path sends the
    /// whole document). Incomplete designs save; what cannot be placed is
    /// flagged when it is solved. A part or group keeps its thing (its
    /// node) for as long as it keeps its mark.
    pub fn save_design(
        &self,
        p: &Principal,
        id: NodeRef,
        body: SaveDesign,
    ) -> SesResult<DesignDto> {
        let (project, thing, saved) = self.open_design(p, id)?;
        self.edit_access(p, project)?;
        let mut d = body.design;
        validate(&mut d)?;
        let top = saved.model.get(&thing).expect("open_design found it");
        if d.name.trim().is_empty() {
            d.name = top.name.clone();
        } else {
            d.name = d.name.trim().to_string();
        }
        let next = body.revision + 1;
        let in_model = top.place.is_some();
        let stamps = [(REVISION, next.to_string()), (UPDATED_AT, now_ms().to_string())];
        let write = || self.write_design(p, project, Some(&thing), Some(body.revision), &d, &stamps);
        let (id, saved) = if in_model {
            // One of the model's edits, so it is undone in its turn.
            let mut done = None;
            self.journaled(p, project, || {
                let w = write()?;
                let model = self.drawn_of(project, &w.1);
                done = Some(w);
                model
            })?;
            done.ok_or_else(|| SesError::Internal("the design was not saved".into()))?
        } else {
            write()?
        };
        self.design_dto(p, project, &id, &saved)
    }

    pub fn delete_design(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        let (project, thing, _) = self.open_design(p, id)?;
        self.edit_access(p, project)?;
        let mut tries = 0;
        loop {
            tries += 1;
            let saved = self.system().load(p, project)?;
            let Some(top) = saved.model.get(&thing) else {
                return Ok(());
            };
            let name = top.name.clone();
            if top.place.is_some() {
                return Err(super::built::still_shown(&name));
            }
            let mut model = saved.model.clone();
            model
                .things
                .retain(|t| !model_within(&saved.model, &t.id, &thing));
            match self.system().save(
                p,
                project,
                saved.revision,
                saved.root.as_ref(),
                &model,
                &saved.flows,
            ) {
                Ok(_) => {
                    self.note(project, p, &format!("Removed design {name}"));
                    return Ok(());
                }
                Err(SesError::Conflict(_)) if tries < 4 => continue,
                Err(e) => return Err(e),
            }
        }
    }

    /// Copy every design saved before step 4 into its project's system
    /// (copy-and-convert, ADR 0036). The old nodes stay as they were; the
    /// new design thing names the one it came from, so an old id still
    /// opens it and a second run copies nothing. Answers how many moved.
    pub fn move_designs(&self) -> SesResult<usize> {
        let mut moved = 0;
        for (old, rec) in store::all::<DesignRec>(self.graph.as_ref())? {
            let p = service_principal();
            if self.graph.get(&rec.project)?.is_none() {
                continue;
            }
            let saved = self.system().load(&p, rec.project)?;
            let key = old.to_string();
            if saved
                .model
                .things
                .iter()
                .any(|t| t.props.get(MOVED_FROM) == Some(&key))
            {
                continue;
            }
            let design = self.read_design(old, &rec)?;
            self.write_design(
                &p,
                rec.project,
                None,
                None,
                &design,
                &[
                    (MOVED_FROM, key),
                    (REVISION, rec.revision.to_string()),
                    (CREATED_AT, rec.created_at.to_string()),
                    (UPDATED_AT, rec.updated_at.to_string()),
                ],
            )?;
            moved += 1;
        }
        Ok(moved)
    }
}

/// Checks a design before it is saved, and tidies its ids and value names.
fn validate(d: &mut Design) -> SesResult<()> {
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

    Ok(())
}

fn node_of(id: &ThingId) -> SesResult<NodeRef> {
    id.as_str()
        .parse()
        .map_err(|_| SesError::Internal(format!("{id} is not a node")))
}

/// What a design's thing starts with.
pub(super) fn stamp_new(t: &mut Thing) {
    let now = now_ms().to_string();
    for (k, v) in [(REVISION, "1".to_string()), (CREATED_AT, now.clone()), (UPDATED_AT, now)] {
        t.props.insert(k.into(), v);
    }
}

fn revision_of(t: &Thing) -> u32 {
    t.props
        .get(REVISION)
        .and_then(|r| r.parse().ok())
        .unwrap_or(1)
}

fn stamp(t: &Thing, key: &str) -> i64 {
    t.props.get(key).and_then(|r| r.parse().ok()).unwrap_or(0)
}

/// `thing` is `ancestor` or inside it.
fn model_within(model: &Model, thing: &ThingId, ancestor: &ThingId) -> bool {
    model.within(thing, ancestor)
}

/// Who moves old designs on start: the server itself. The store is asked
/// as a trusted suite, so the name is only for the record.
pub(super) fn service_principal() -> Principal {
    Principal {
        person: NodeRef::new(spaces::PERSON.id, 0),
        name: "SES".into(),
        email: String::new(),
        roles: vec![ses_ports::Role::Admin],
    }
}

pub(super) fn legacy_converters() -> Vec<ses_ports::migrate::Converter> {
    use super::legacy::of;
    vec![of::<DesignRec>(), of::<PartRec>(), of::<GroupRec>()]
}

#[cfg(test)]
impl DraftService {
    /// A design as it was stored before step 4: P1, and P2 sitting on its
    /// top 6" in, both in E1.
    pub(super) fn write_old_design(&self, project: NodeRef) -> NodeRef {
        use crate::design::{Body, GroupLevel};
        use ses_ports::{Endpoint, NewEdge, Op};
        let g = self.graph.as_ref();
        let id = g.alloc_node(spaces::DESIGN).unwrap();
        let e1 = g.alloc_node(spaces::DESIGN_ELEMENT).unwrap();
        let p1 = g.alloc_node(spaces::DESIGN_PART).unwrap();
        let p2 = g.alloc_node(spaces::DESIGN_PART).unwrap();
        let part = |mark: &str| Part {
            id: mark.into(),
            name: format!("Plate {mark}"),
            role: String::new(),
            material: "A36".into(),
            group: None,
            body: Body::Block {
                x: "2'".into(),
                y: "1'".into(),
                z: "1/2\"".into(),
            },
            holes: vec![],
            place: None,
            repeat: None,
            rels: vec![],
        };
        let in_design = |n: NodeRef, k: usize| {
            Op::Link(
                NewEdge::new(
                    kinds::IN_DESIGN,
                    vec![Endpoint::new("node", n), Endpoint::new("design", id)],
                )
                .attr("order", format!("{k:05}")),
            )
        };
        let member = |n: NodeRef| {
            Op::Link(NewEdge::new(
                kinds::MEMBER_OF,
                vec![Endpoint::new("member", n), Endpoint::new("group", e1)],
            ))
        };
        g.apply(vec![
            store::put(
                id,
                &DesignRec {
                    project,
                    name: "Old bar".into(),
                    units: System::Imperial,
                    values: vec![],
                    revision: 3,
                    updated_by: None,
                    created_at: 1,
                    updated_at: 2,
                },
            )
            .unwrap(),
            Op::Link(NewEdge::new(
                kinds::DESIGN_OF,
                vec![
                    Endpoint::new("design", id),
                    Endpoint::new("project", project),
                ],
            )),
            store::put(
                e1,
                &GroupRec {
                    design: id,
                    group: Group {
                        id: "E1".into(),
                        name: "Lug".into(),
                        kind: String::new(),
                        level: GroupLevel::Element,
                        parent: None,
                        repeat: None,
                    },
                    order: 0,
                },
            )
            .unwrap(),
            in_design(e1, 0),
            store::put(
                p1,
                &PartRec {
                    design: id,
                    part: part("P1"),
                    order: 0,
                },
            )
            .unwrap(),
            in_design(p1, 0),
            member(p1),
            store::put(
                p2,
                &PartRec {
                    design: id,
                    part: part("P2"),
                    order: 1,
                },
            )
            .unwrap(),
            in_design(p2, 1),
            member(p2),
            Op::Link(
                NewEdge::new(
                    kinds::SITS_ON,
                    vec![Endpoint::new("placed", p2), Endpoint::new("on", p1)],
                )
                .attr("face", "top")
                .attr("at", "6\"|0")
                .attr("turn", "0")
                .attr("source", "typed"),
            ),
        ])
        .unwrap();
        id
    }
}

pub(super) fn register_documents(docs: &ses_ports::Documents) {
    // A design is the system thing that carries a `revision`; every save
    // writes it.
    docs.register(spaces::SYSTEM_THING, |g, node, _| {
        let props = ses_system_store::thing_props(g, *node)
            .map_err(|e| ses_ports::GraphError::Codec(e.to_string()))?;
        let Some(revision) = props.and_then(|p| p.get(REVISION)?.parse::<u64>().ok()) else {
            return Ok(Vec::new());
        };
        let Ok(project) = ses_system_store::project_of(g, *node) else {
            return Ok(Vec::new());
        };
        Ok(vec![ses_ports::Doc::project(project, crate::keys::design(node), revision)])
    });
}
