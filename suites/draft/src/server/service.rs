//! Drafting suite records and the service behind `/api/draft`.
//!
//! Who may do what: an assembly follows its project's access. Anyone who
//! can see the project sees its assemblies, their relations and sections;
//! project members who draft (admins, engineers, drafters) add, change and
//! remove them.
//!
//! What is stored and what is not: the graph holds one node per assembly,
//! the assembly's fields as JSON (the record of truth). Relations, clouds
//! and fingerprints are derived. They are cached here per revision and
//! rebuilt on demand, so a lost cache costs time, never data.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use ses_ports::{
    ActivityLog, Endpoint, Graph, NewEdge, NodeRef, Op, Principal, ProjectAccess,
    ProjectWork, SesError, SesResult, now_ms, spaces,
};

use crate::cloud;
use crate::dto::*;
use crate::fingerprint;
use crate::index::{MemoryIndex, ShapeIndex};
use crate::kinds;
use crate::model::Assembly;
use crate::relate::{self, Options, Relations};
use crate::slice;
use crate::starters;
use crate::view;

use super::store::{self, Stored};

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct AssemblyRec {
    /// The `draft.assembly_of` edge (see `store.rs`).
    pub(super) project: NodeRef,
    pub(super) assembly: Assembly,
    #[serde(default)]
    pub(super) revision: u32,
    #[serde(default)]
    pub(super) starter: Option<String>,
    #[serde(default)]
    pub(super) created_by: Option<NodeRef>,
    #[serde(default)]
    pub(super) created_at: i64,
    #[serde(default)]
    pub(super) updated_at: i64,
}

impl Stored for AssemblyRec {
    const SPACE: ses_ports::SpaceDecl = spaces::DRAFT_ASSEMBLY;
    const REFS: &'static [store::Ref] = &[
        store::r("project", kinds::ASSEMBLY_OF, "assembly", "project", false),
        store::CREATED_BY,
    ];
}

impl DraftService {
    fn all_assemblies(&self) -> SesResult<Vec<(NodeRef, AssemblyRec)>> {
        store::all(self.graph.as_ref())
    }
}

impl AssemblyRec {
    fn summary(&self, id: NodeRef) -> AssemblySummary {
        AssemblySummary {
            id,
            project: self.project,
            name: self.assembly.name.clone(),
            units: self.assembly.units.clone(),
            parts: self.assembly.parts.len(),
            beads: self.assembly.beads.len(),
            zones: self.assembly.zones.len(),
            revision: self.revision,
            starter: self.starter.clone(),
            updated_at: self.updated_at,
            in_model: false,
        }
    }
}

/// Derived results for one revision of one assembly.
#[derive(Default)]
struct Derived {
    revision: u32,
    relations: Option<Arc<RelationsDto>>,
    view: Option<Arc<ViewDto>>,
}

pub struct DraftService {
    pub(super) graph: Arc<dyn Graph>,
    pub(super) work: Arc<dyn ProjectWork>,
    pub(super) activity: Arc<dyn ActivityLog>,
    /// Where part and joint fingerprints go. In memory by default; a
    /// ruvector index plugs in through [`DraftService::with_index`].
    index: Arc<dyn ShapeIndex>,
    derived: Mutex<HashMap<NodeRef, Derived>>,
    /// Which revision of each assembly is in the index, under which keys.
    indexed: Mutex<HashMap<NodeRef, (u32, Vec<String>)>>,
    options: Options,
    pub(super) building: Arc<dyn ses_ports::BuildingSource>,
    /// The shear wall sheets of drawn walls (ADR 0143).
    pub(super) walls: Arc<dyn ses_ports::WallChecks>,
    /// What the analysis sheets say of built members (ADR 0158).
    pub(super) members: Arc<dyn ses_ports::MemberChecks>,
    /// Where PDFs read into drawing sets are kept (the project's files).
    pub(super) files: Arc<dyn ses_ports::ProjectFiles>,
    /// Undo and redo of drawn-model edits, by project and person (ADR 0094).
    pub(super) journals: Mutex<HashMap<(NodeRef, NodeRef), super::undo::Journal>>,
    /// Pieces deleted from a drawing, by its node and their id, for when an
    /// undo brings one back.
    pub(super) lost: Mutex<HashMap<(NodeRef, u32), super::drawing::Gone>>,
    /// The systems things can be in (ADR 0188).
    pub(super) systems: ses_system::SystemLibrary,
    /// The original sheets behind the last few views looked at, by the view
    /// and the PDFs they came from (ADR 0173).
    pub(super) sheets: Mutex<Vec<(String, Vec<crate::scan::SheetPicture>)>>,
}

/// Point spacing for the field view when the caller does not ask.
pub const VIEW_SPACING: f64 = 0.75;
/// Point spacing for part fingerprints (the tests tune against this).
const PRINT_SPACING: f64 = 0.75;

impl DraftService {
    pub fn new(
        graph: Arc<dyn Graph>,
        work: Arc<dyn ProjectWork>,
        activity: Arc<dyn ActivityLog>,
    ) -> Self {
        Self {
            graph,
            work,
            activity,
            index: Arc::new(MemoryIndex::default()),
            derived: Mutex::new(HashMap::new()),
            indexed: Mutex::new(HashMap::new()),
            options: Options::default(),
            building: Arc::new(ses_ports::NoBuilding),
            walls: Arc::new(ses_ports::NoWallChecks),
            members: Arc::new(ses_ports::NoMemberChecks),
            files: Arc::new(ses_ports::NoFiles),
            journals: Mutex::new(HashMap::new()),
            lost: Default::default(),
            systems: ses_system::builtin_systems().expect("the shipped systems parse"),
            sheets: Default::default(),
        }
    }

    /// Use other systems than the shipped ones.
    pub fn with_systems(mut self, systems: ses_system::SystemLibrary) -> Self {
        self.systems = systems;
        self
    }

    /// Who checks drawn walls, for the uplift at their holdowns.
    pub fn with_wall_checks(mut self, walls: Arc<dyn ses_ports::WallChecks>) -> Self {
        self.walls = walls;
        self
    }

    /// Who checks built members, for the sizes on the structural sheets.
    pub fn with_member_checks(mut self, members: Arc<dyn ses_ports::MemberChecks>) -> Self {
        self.members = members;
        self
    }

    /// Where the project's building (the criteria's assemblies) is read.
    pub fn with_building(mut self, building: Arc<dyn ses_ports::BuildingSource>) -> Self {
        self.building = building;
        self
    }

    /// Keep the PDFs read into drawing sets in the project's files (ADR
    /// 0064).
    pub fn with_files(mut self, files: Arc<dyn ses_ports::ProjectFiles>) -> Self {
        self.files = files;
        self
    }


    /// Use another vector index (ruvector, for one). It starts empty and
    /// fills as assemblies are related, so nothing has to be migrated.
    pub fn with_index(mut self, index: Arc<dyn ShapeIndex>) -> Self {
        self.index = index;
        self
    }

    // --- access -----------------------------------------------------------

    pub(super) fn access(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectAccess> {
        let a = self.work.access(p, project)?;
        if a.read {
            Ok(a)
        } else {
            Err(SesError::Forbidden("You are not on this project".into()))
        }
    }

    pub(super) fn can_edit(p: &Principal, a: ProjectAccess) -> bool {
        a.work && crate::drafts(p)
    }

    pub(super) fn edit_access(&self, p: &Principal, project: NodeRef) -> SesResult<()> {
        let a = self.access(p, project)?;
        if Self::can_edit(p, a) {
            Ok(())
        } else {
            Err(SesError::Forbidden(
                "Only project members who draft (admins, engineers, drafters) can change assemblies"
                    .into(),
            ))
        }
    }

    // --- storage ----------------------------------------------------------

    pub(super) fn load(&self, id: NodeRef) -> SesResult<AssemblyRec> {
        if id.space != spaces::DRAFT_ASSEMBLY.id {
            return Err(SesError::Invalid("That is not an assembly".into()));
        }
        store::read::<AssemblyRec>(self.graph.as_ref(), id)?
            .ok_or_else(|| SesError::NotFound("Assembly not found".into()))
    }

    /// Load and check the caller may read it.
    fn read(&self, p: &Principal, id: NodeRef) -> SesResult<(AssemblyRec, ProjectAccess)> {
        let rec = self.load(id)?;
        let a = self.access(p, rec.project)?;
        Ok((rec, a))
    }

    fn dto(&self, p: &Principal, id: NodeRef, rec: AssemblyRec, a: ProjectAccess) -> AssemblyDto {
        AssemblyDto {
            summary: rec.summary(id),
            assembly: rec.assembly,
            can_edit: Self::can_edit(p, a),
        }
    }

    pub(super) fn note(&self, project: NodeRef, actor: &Principal, summary: &str) {
        if let Err(e) = self.activity.record(project, actor.person, summary) {
            tracing::warn!("activity entry not recorded: {e}");
        }
    }

    fn forget(&self, id: NodeRef) {
        if let Ok(mut d) = self.derived.lock() {
            d.remove(&id);
        }
    }

    // --- assemblies -------------------------------------------------------

    pub fn starters(&self) -> Vec<StarterDto> {
        starters::ALL
            .iter()
            .map(|s| {
                let a = (s.build)();
                StarterDto {
                    key: s.key.into(),
                    name: s.name.into(),
                    parts: a.parts.len(),
                    beads: a.beads.len(),
                    zones: a.zones.len(),
                }
            })
            .collect()
    }

    pub fn list(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<AssemblySummary>> {
        self.access(p, project)?;
        let mut out = Vec::new();
        let model = self.system().load(p, project)?.model;
        for (id, rec) in
            store::under::<AssemblyRec>(self.graph.as_ref(), project, &AssemblyRec::REFS[0])?
        {
            out.push(AssemblySummary { in_model: Self::shows(&model, id), ..rec.summary(id) });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    pub fn create(
        &self,
        p: &Principal,
        project: NodeRef,
        new: NewAssembly,
    ) -> SesResult<AssemblyDto> {
        self.edit_access(p, project)?;
        let (mut assembly, starter) = match (new.starter, new.assembly) {
            (Some(_), Some(_)) => {
                return Err(SesError::Invalid(
                    "Give a starter or an assembly, not both".into(),
                ));
            }
            (Some(key), None) => {
                let s = starters::find(&key).ok_or_else(|| {
                    SesError::Invalid(format!("There is no starter called {key}"))
                })?;
                ((s.build)(), Some(s.key.to_string()))
            }
            (None, Some(a)) => (a, None),
            (None, None) => {
                return Err(SesError::Invalid(
                    "Choose a starter or send an assembly".into(),
                ));
            }
        };
        if let Some(name) = new.name {
            assembly.name = name.trim().to_string();
        }
        assembly.check().map_err(SesError::Invalid)?;
        let now = now_ms();
        let rec = AssemblyRec {
            project,
            assembly,
            revision: 1,
            starter,
            created_by: Some(p.person),
            created_at: now,
            updated_at: now,
        };
        let id = self.graph.alloc_node(spaces::DRAFT_ASSEMBLY)?;
        self.graph.apply(vec![
            store::put(id, &rec)?,
            Op::Link(store::edge(&store::CREATED_BY, id, p.person)),
            Op::Link(NewEdge::new(
                kinds::ASSEMBLY_OF,
                vec![
                    Endpoint::new("assembly", id),
                    Endpoint::new("project", project),
                ],
            )),
        ])?;
        self.note(
            project,
            p,
            &format!("Added drafting assembly {}", rec.assembly.name),
        );
        let a = self.access(p, project)?;
        Ok(self.dto(p, id, rec, a))
    }

    pub fn get(&self, p: &Principal, id: NodeRef) -> SesResult<AssemblyDto> {
        let (rec, a) = self.read(p, id)?;
        Ok(self.dto(p, id, rec, a))
    }

    /// Change an assembly: read it, check the caller's revision, apply
    /// `change`, check the result and store it as the next revision.
    fn change(
        &self,
        p: &Principal,
        id: NodeRef,
        revision: u32,
        change: impl FnOnce(&mut Assembly) -> SesResult<()>,
    ) -> SesResult<AssemblyDto> {
        let _guard = self.graph.command();
        let mut rec = self.load(id)?;
        self.edit_access(p, rec.project)?;
        if revision != rec.revision {
            return Err(SesError::Conflict(format!(
                "Someone saved this assembly since you opened it (revision {} is newer than {revision}). Reload to see their changes.",
                rec.revision
            )));
        }
        change(&mut rec.assembly)?;
        rec.assembly.check().map_err(SesError::Invalid)?;
        rec.revision += 1;
        rec.updated_at = now_ms();
        self.graph.apply(vec![store::put(id, &rec)?])?;
        self.forget(id);
        self.refit(p, rec.project, id)?;
        let a = self.access(p, rec.project)?;
        Ok(self.dto(p, id, rec, a))
    }

    pub fn save(&self, p: &Principal, id: NodeRef, body: SaveAssembly) -> SesResult<AssemblyDto> {
        self.change(p, id, body.revision, |a| {
            *a = body.assembly;
            Ok(())
        })
    }

    pub fn move_part(
        &self,
        p: &Principal,
        id: NodeRef,
        mark: &str,
        body: MovePart,
    ) -> SesResult<AssemblyDto> {
        if !body.by.iter().all(|x| x.is_finite()) || crate::geom::len(body.by) > 1.0e4 {
            return Err(SesError::Invalid(
                "That move is not a sensible distance".into(),
            ));
        }
        self.change(p, id, body.revision, |a| {
            let part = a
                .parts
                .iter_mut()
                .find(|x| x.mark == mark)
                .ok_or_else(|| SesError::NotFound(format!("There is no part {mark}")))?;
            part.shape.translate(body.by);
            Ok(())
        })
    }

    pub fn edit_part(
        &self,
        p: &Principal,
        id: NodeRef,
        mark: &str,
        body: EditPart,
    ) -> SesResult<AssemblyDto> {
        self.change(p, id, body.revision, |a| {
            let part = a
                .parts
                .iter_mut()
                .find(|x| x.mark == mark)
                .ok_or_else(|| SesError::NotFound(format!("There is no part {mark}")))?;
            let clean = |label: &str, v: String, required: bool| -> SesResult<String> {
                let v = v.trim().to_string();
                if required && v.is_empty() {
                    return Err(SesError::Invalid(format!("{label} is required")));
                }
                if v.chars().count() > 200 {
                    return Err(SesError::Invalid(format!("{label} is too long")));
                }
                Ok(v)
            };
            if let Some(v) = body.name {
                part.name = clean("Name", v, true)?;
            }
            if let Some(v) = body.role {
                part.role = clean("Role", v, false)?;
            }
            if let Some(v) = body.material {
                part.material = clean("Material", v, false)?;
            }
            Ok(())
        })
    }

    pub fn delete(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        let _guard = self.graph.command();
        let rec = self.load(id)?;
        self.edit_access(p, rec.project)?;
        if Self::shows(&self.system().load(p, rec.project)?.model, id) {
            return Err(super::built::still_shown(&rec.assembly.name));
        }
        let mut ops: Vec<Op> = self
            .graph
            .edges_at(&id, Some(kinds::ASSEMBLY_OF))?
            .into_iter()
            .map(|e| Op::Unlink(e.id))
            .collect();
        ops.push(Op::Delete { node: id });
        self.graph.apply(ops)?;
        self.forget(id);
        self.unindex(id);
        self.note(
            rec.project,
            p,
            &format!("Removed drafting assembly {}", rec.assembly.name),
        );
        Ok(())
    }

    // --- derived ----------------------------------------------------------

    fn cached<T>(
        &self,
        id: NodeRef,
        revision: u32,
        pick: impl Fn(&Derived) -> Option<T>,
    ) -> Option<T> {
        let d = self.derived.lock().ok()?;
        d.get(&id).filter(|d| d.revision == revision).and_then(pick)
    }

    fn store(&self, id: NodeRef, revision: u32, put: impl FnOnce(&mut Derived)) {
        if let Ok(mut d) = self.derived.lock() {
            let e = d.entry(id).or_default();
            if e.revision != revision {
                *e = Derived {
                    revision,
                    ..Derived::default()
                };
            }
            put(e);
        }
    }

    fn relations_of(&self, id: NodeRef, rec: &AssemblyRec) -> Arc<RelationsDto> {
        if let Some(r) = self.cached(id, rec.revision, |d| d.relations.clone()) {
            return r;
        }
        let t = Instant::now();
        let relations = relate::relate(&rec.assembly, &self.options);
        let dto = Arc::new(RelationsDto {
            revision: rec.revision,
            millis: t.elapsed().as_millis() as u64,
            relations,
        });
        self.store(id, rec.revision, |d| d.relations = Some(dto.clone()));
        self.reindex(id, rec, &dto.relations);
        dto
    }

    pub fn relations(&self, p: &Principal, id: NodeRef) -> SesResult<RelationsDto> {
        let (rec, _) = self.read(p, id)?;
        Ok((*self.relations_of(id, &rec)).clone())
    }

    /// The assembly as the drafting window draws it (ADR 0026).
    pub fn scene(&self, p: &Principal, id: NodeRef) -> SesResult<ses_view::Scene> {
        let (rec, _) = self.read(p, id)?;
        Ok(crate::scene::from_assembly(&rec.assembly))
    }

    pub fn view(&self, p: &Principal, id: NodeRef, spacing: Option<f64>) -> SesResult<ViewDto> {
        let (rec, _) = self.read(p, id)?;
        let asked = spacing.unwrap_or(VIEW_SPACING);
        if !(asked.is_finite() && asked > 0.0) {
            return Err(SesError::Invalid(
                "Spacing must be a positive distance".into(),
            ));
        }
        let spacing = view::view_spacing(&rec.assembly, asked);
        let default = spacing == view::view_spacing(&rec.assembly, VIEW_SPACING);
        if default && let Some(v) = self.cached(id, rec.revision, |d| d.view.clone()) {
            return Ok((*v).clone());
        }
        let v = Arc::new(view::build_view(
            &rec.assembly,
            rec.revision,
            spacing,
            self.options.seed,
        ));
        if default {
            self.store(id, rec.revision, |d| d.view = Some(v.clone()));
        }
        Ok((*v).clone())
    }

    pub fn slice(&self, p: &Principal, id: NodeRef, req: SliceRequest) -> SesResult<SliceDto> {
        let (rec, _) = self.read(p, id)?;
        view::check_slice(&req).map_err(SesError::Invalid)?;
        let name = if req.name.trim().is_empty() {
            "Section".to_string()
        } else {
            req.name.clone()
        };
        let s = slice::slice(
            &rec.assembly,
            &name,
            req.origin,
            req.u,
            req.v,
            req.width,
            req.height,
            req.step,
        );
        Ok(view::encode_slice(&s, &rec.assembly))
    }

    // --- similarity -------------------------------------------------------

    fn index_key(id: NodeRef, key: &str) -> String {
        format!("{id}/{key}")
    }

    fn parse_key(key: &str) -> Option<(NodeRef, &str)> {
        let (id, rest) = key.split_once('/')?;
        Some((id.parse().ok()?, rest))
    }

    fn unindex(&self, id: NodeRef) {
        let old = self.indexed.lock().ok().and_then(|mut m| m.remove(&id));
        for key in old.map(|o| o.1).unwrap_or_default() {
            self.index.remove(&key);
        }
    }

    /// Put this revision's part and joint fingerprints in the index, in
    /// place of the last revision's.
    fn reindex(&self, id: NodeRef, rec: &AssemblyRec, rel: &Relations) {
        let current = self
            .indexed
            .lock()
            .ok()
            .and_then(|m| m.get(&id).map(|e| e.0));
        if current == Some(rec.revision) {
            return;
        }
        self.unindex(id);
        let asm = &rec.assembly;
        let mut keys = Vec::new();
        for (i, part) in asm.parts.iter().enumerate() {
            let c = cloud::sample(&part.shape, PRINT_SPACING, i as u64);
            let key = Self::index_key(id, &part.mark);
            self.index
                .upsert(&key, "part", fingerprint::part_vector(&c, &part.shape, 1));
            keys.push(key);
        }
        for (c, jk) in rel.contacts.iter().zip(view::joint_keys(rel)) {
            if let (Some(a), Some(b)) = (asm.part(&c.a), asm.part(&c.b)) {
                let key = Self::index_key(id, &jk);
                self.index.upsert(
                    &key,
                    "joint",
                    fingerprint::joint_vector(c, &a.shape, &b.shape),
                );
                keys.push(key);
            }
        }
        if let Ok(mut m) = self.indexed.lock() {
            m.insert(id, (rec.revision, keys));
        }
    }

    /// Parts or joints like one of this assembly's, across every assembly
    /// the caller can see. Assemblies not yet related are related first,
    /// so the first search after a restart is slower than the rest.
    pub fn similar(
        &self,
        p: &Principal,
        id: NodeRef,
        q: SimilarQuery,
    ) -> SesResult<Vec<SimilarHit>> {
        let (rec, _) = self.read(p, id)?;
        let k = q.k.clamp(1, 100);
        let rel = self.relations_of(id, &rec);
        let probe = match q.kind {
            SimilarKind::Part => {
                let part = rec
                    .assembly
                    .part(&q.key)
                    .ok_or_else(|| SesError::NotFound(format!("There is no part {}", q.key)))?;
                let c = cloud::sample(&part.shape, PRINT_SPACING, 99);
                fingerprint::part_vector(&c, &part.shape, 1)
            }
            SimilarKind::Joint => {
                let keys = view::joint_keys(&rel.relations);
                let at = keys
                    .iter()
                    .position(|k| *k == q.key)
                    .ok_or_else(|| SesError::NotFound(format!("There is no joint {}", q.key)))?;
                let c = &rel.relations.contacts[at];
                let (a, b) = (rec.assembly.part(&c.a), rec.assembly.part(&c.b));
                let (Some(a), Some(b)) = (a, b) else {
                    return Err(SesError::Internal("joint names a missing part".into()));
                };
                fingerprint::joint_vector(c, &a.shape, &b.shape)
            }
        };
        // Make sure every assembly the caller can see is in the index.
        let mut names: HashMap<NodeRef, (String, NodeRef)> = HashMap::new();
        for (other, orec) in self
            .all_assemblies()?
        {
            if !self
                .work
                .access(p, orec.project)
                .map(|a| a.read)
                .unwrap_or(false)
            {
                continue;
            }
            if other != id {
                self.relations_of(other, &orec);
            }
            names.insert(other, (orec.assembly.name.clone(), orec.project));
        }
        let kind = match q.kind {
            SimilarKind::Part => "part",
            SimilarKind::Joint => "joint",
        };
        let me = Self::index_key(id, &q.key);
        // Ask for more than k: hits the caller may not see are dropped.
        let mut out = Vec::new();
        for h in self.index.nearest(kind, &probe, (k + 1) * 4 + names.len()) {
            if h.key == me {
                continue;
            }
            let Some((aid, key)) = Self::parse_key(&h.key) else {
                continue;
            };
            let Some((name, project)) = names.get(&aid) else {
                continue;
            };
            out.push(SimilarHit {
                assembly: aid,
                assembly_name: name.clone(),
                project: *project,
                key: key.to_string(),
                score: h.score,
            });
            if out.len() == k {
                break;
            }
        }
        Ok(out)
    }
}

pub(super) fn legacy_converters() -> Vec<ses_ports::migrate::Converter> {
    vec![super::legacy::of::<AssemblyRec>()]
}

pub(super) fn register_documents(docs: &ses_ports::Documents) {
    docs.register(spaces::DRAFT_ASSEMBLY, |g, node, _| {
        Ok(store::read::<AssemblyRec>(g, *node)
            .map_err(|e| ses_ports::GraphError::Codec(e.to_string()))?
            .map(|rec| ses_ports::Doc::project(rec.project, crate::keys::assembly(node), rec.revision as u64))
            .into_iter()
            .collect())
    });
}
