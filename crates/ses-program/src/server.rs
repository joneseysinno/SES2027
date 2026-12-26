//! Programs on the graph, and `/api/programs` (feature `server`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use ses_calc::{Method, MethodSource};
use ses_ports::http::blocking;
use ses_ports::migrate::content_id;
use ses_ports::{
    Endpoint, ExpectVersion, Graph, GraphExt, NewEdge, NodeRef, Op, Principal, Record, SesError, SesResult, now_ms, spaces,
};

use crate::dto::*;
use crate::{ID_PREFIX, Level, Problem, Program, ProgramMethod, check, kinds};

/// The program as it is now. Field numbers are forever.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct ProgramRec {
    #[n(0)]
    program: Program,
    /// Versions kept so far.
    #[n(1)]
    kept: u32,
    /// Saved since the last one was kept.
    #[n(2)]
    changed: bool,
    #[n(3)]
    changed_ms: i64,
}

impl Record for ProgramRec {}

/// A kept version. Field numbers are forever.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct VersionRec {
    #[n(0)]
    program: Program,
    #[n(1)]
    note: String,
    #[n(2)]
    kept_ms: i64,
}

impl Record for VersionRec {}

const MAX_NOTE: usize = 2000;

pub fn register_documents(docs: &ses_ports::Documents) {
    docs.register_node(spaces::PROGRAM, |n| crate::keys::program(n));
}

/// The node of version `number` of `program`.
fn version_node(program: NodeRef, number: u32) -> NodeRef {
    NodeRef::new(spaces::PROGRAM_VERSION.id, content_id(&format!("program version|{program}|{number}")))
}

fn edge(kind: &str, ends: [(&str, NodeRef); 2]) -> NewEdge {
    NewEdge::new(kind, ends.into_iter().map(|(role, node)| Endpoint::new(role, node)).collect())
}

fn engineer(p: &Principal, what: &str) -> SesResult<()> {
    if p.can_run_analysis() { Ok(()) } else { Err(SesError::Forbidden(format!("Only engineers can {what}."))) }
}

pub struct ProgramStore {
    graph: Arc<dyn Graph>,
    /// The calculator of each program, until another version is kept.
    methods: Mutex<HashMap<NodeRef, Arc<ProgramMethod>>>,
}

impl ProgramStore {
    pub fn new(graph: Arc<dyn Graph>) -> Self {
        ProgramStore { graph, methods: Mutex::default() }
    }

    fn load(&self, id: NodeRef) -> SesResult<(ProgramRec, u64)> {
        let missing = || SesError::NotFound("There is no such sheet to build on.".into());
        if id.space != spaces::PROGRAM.id {
            return Err(missing());
        }
        self.graph.get_record_versioned(&id)?.ok_or_else(missing)
    }

    fn maker(&self, id: NodeRef) -> SesResult<NodeRef> {
        self.graph.follow(&id, kinds::BY, "person")?.ok_or_else(|| SesError::Internal(format!("{id}: a program with no maker")))
    }

    /// Whoever made it, or an administrator. Sharing the work comes with
    /// checking it (plan phase 5).
    fn may_change(&self, p: &Principal, id: NodeRef) -> SesResult<bool> {
        Ok(p.can_run_analysis() && (p.is_admin() || self.maker(id)? == p.person))
    }

    fn check_change(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        if self.may_change(p, id)? {
            Ok(())
        } else {
            Err(SesError::Forbidden("Only the engineer who made this sheet can change it. Copy it to make your own.".into()))
        }
    }

    /// What is wrong with `program`, the codes it cites included.
    fn problems(program: &Program) -> Vec<Problem> {
        let mut out = program.problems();
        for s in &program.steps {
            for c in &s.cites {
                let known = ses_codes::outline::catalog().edition(&c.edition).is_some_and(|e| e.provision(&c.loc).is_some());
                if !known {
                    out.push(Problem {
                        level: Level::Look,
                        at: s.id.clone(),
                        text: format!("The code library has no {} {}, so the sheet prints it without a link.", c.edition, c.loc),
                    });
                }
            }
        }
        out
    }

    fn dto(&self, p: &Principal, id: NodeRef, rec: ProgramRec, revision: u64) -> SesResult<ProgramDto> {
        Ok(ProgramDto {
            id,
            problems: Self::problems(&rec.program),
            program: rec.program,
            revision,
            kept: rec.kept,
            method: (rec.kept > 0).then(|| format!("{ID_PREFIX}{id}")),
            changed: rec.changed,
            by: self.maker(id)?,
            changed_at: rec.changed_ms,
            can_change: self.may_change(p, id)?,
        })
    }

    pub fn list(&self, p: &Principal) -> SesResult<Vec<ProgramRow>> {
        engineer(p, "see the sheets people build")?;
        let mut out = Vec::new();
        for (id, rec) in self.graph.list_records::<ProgramRec>(spaces::PROGRAM)? {
            let by = self.maker(id)?;
            out.push(ProgramRow { id, name: rec.program.name, about: rec.program.about, kept: rec.kept, by, changed_at: rec.changed_ms });
        }
        out.sort_by_key(|r| (r.name.to_lowercase(), r.id));
        Ok(out)
    }

    pub fn get(&self, p: &Principal, id: NodeRef) -> SesResult<ProgramDto> {
        engineer(p, "see the sheets people build")?;
        let (rec, revision) = self.load(id)?;
        self.dto(p, id, rec, revision)
    }

    pub fn create(&self, p: &Principal, program: Program) -> SesResult<ProgramDto> {
        engineer(p, "build sheets")?;
        fits(&program)?;
        let id = self.graph.alloc_node(spaces::PROGRAM)?;
        let rec = ProgramRec { program, kept: 0, changed: true, changed_ms: now_ms() };
        self.graph.apply(vec![
            Op::put_record(id, &rec)?,
            Op::Link(edge(kinds::BY, [("program", id), ("person", p.person)])),
            Op::Link(edge(kinds::LAST, [("program", id), ("person", p.person)])),
        ])?;
        self.get(p, id)
    }

    /// Save it as it is, finished or not. What is wrong comes back with it.
    pub fn save(&self, p: &Principal, id: NodeRef, program: Program, expect: ExpectVersion) -> SesResult<ProgramDto> {
        let (was, _) = self.load(id)?;
        self.check_change(p, id)?;
        fits(&program)?;
        let changed = was.changed || was.program != program;
        let mut ops: Vec<Op> = expect.op(id).into_iter().collect();
        ops.push(Op::put_record(id, &ProgramRec { program, kept: was.kept, changed, changed_ms: now_ms() })?);
        self.last_saved_by(p, id, &mut ops)?;
        self.graph.apply(ops)?;
        self.get(p, id)
    }

    fn last_saved_by(&self, p: &Principal, id: NodeRef, ops: &mut Vec<Op>) -> SesResult<()> {
        if self.graph.follow(&id, kinds::LAST, "person")? != Some(p.person) {
            ops.extend(self.graph.edges_at(&id, Some(kinds::LAST))?.iter().map(|e| Op::Unlink(e.id)));
            ops.push(Op::Link(edge(kinds::LAST, [("program", id), ("person", p.person)])));
        }
        Ok(())
    }

    /// Keep it as the next version, which sheets are then made with.
    pub fn keep(&self, p: &Principal, id: NodeRef, body: Keep, expect: ExpectVersion) -> SesResult<ProgramDto> {
        let (mut rec, revision) = self.load(id)?;
        self.check_change(p, id)?;
        if body.note.len() > MAX_NOTE {
            return Err(SesError::Invalid(format!("The note is longer than {MAX_NOTE} characters.")));
        }
        if !rec.changed {
            return Err(SesError::Invalid("Nothing changed since the last version was kept.".into()));
        }
        if let Some(first) = rec.program.problems().into_iter().find(|p| p.level == Level::Wrong) {
            let at = if first.at.is_empty() { String::new() } else { format!("{}: ", first.at) };
            return Err(SesError::Invalid(format!("Fix this first. {at}{}", first.text)));
        }
        let starts = rec.program.inputs.iter().map(|i| (i.id.clone(), i.start)).collect();
        if let Err(why) = rec.program.run("", &starts) {
            return Err(SesError::Invalid(format!("It does not work out with its starting values. {why}.")));
        }
        if rec.kept >= u32::from(u16::MAX) {
            return Err(SesError::Invalid("That is too many versions.".into()));
        }
        let number = rec.kept + 1;
        let version = version_node(id, number);
        let now = now_ms();
        let mut ops = vec![
            // Two people keeping at once must not both write version `number`.
            Op::Expect { node: id, version: expect.version.unwrap_or(revision) },
            Op::Expect { node: version, version: 0 },
            Op::put_record(version, &VersionRec { program: rec.program.clone(), note: body.note.trim().into(), kept_ms: now })?,
            Op::Link(edge(kinds::VERSION_OF, [("version", version), ("program", id)]).attr("number", number.to_string())),
            Op::Link(edge(kinds::KEPT_BY, [("version", version), ("person", p.person)])),
        ];
        for s in &rec.program.steps {
            for c in &s.cites {
                let provision = ses_codes::ids::provision(&c.edition, &c.loc);
                if self.graph.get(&provision)?.is_some() {
                    ops.push(Op::Link(edge(kinds::CITES, [("version", version), ("provision", provision)]).attr("step", &s.id)));
                }
            }
        }
        (rec.kept, rec.changed) = (number, false);
        ops.push(Op::put_record(id, &rec)?);
        self.graph.apply(ops)?;
        self.get(p, id)
    }

    /// The kept versions, newest first.
    pub fn versions(&self, p: &Principal, id: NodeRef) -> SesResult<Vec<VersionDto>> {
        engineer(p, "see the sheets people build")?;
        let (rec, _) = self.load(id)?;
        let mut out = Vec::new();
        for number in (1..=rec.kept).rev() {
            let node = version_node(id, number);
            let v = self.version(id, number)?;
            let by = self.graph.follow(&node, kinds::KEPT_BY, "person")?;
            let by = by.ok_or_else(|| SesError::Internal(format!("{node}: a version nobody kept")))?;
            out.push(VersionDto { number, program: v.program, note: v.note, by, kept_at: v.kept_ms });
        }
        Ok(out)
    }

    fn version(&self, id: NodeRef, number: u32) -> SesResult<VersionRec> {
        let found = self.graph.get_record(&version_node(id, number))?;
        found.ok_or_else(|| SesError::Internal(format!("{id}: version {number} is missing")))
    }

    /// Throw away a program no version of was kept. One with versions stays:
    /// sheets are made with them.
    pub fn delete(&self, p: &Principal, id: NodeRef) -> SesResult<()> {
        let (rec, revision) = self.load(id)?;
        self.check_change(p, id)?;
        if rec.kept > 0 {
            return Err(SesError::Invalid("A version of this sheet was kept, so it cannot be deleted: calculations may use it.".into()));
        }
        let mut ops = vec![Op::Expect { node: id, version: revision }];
        ops.extend(self.graph.edges_at(&id, None)?.iter().map(|e| Op::Unlink(e.id)));
        ops.push(Op::Delete { node: id });
        self.graph.apply(ops)?;
        Ok(())
    }

    /// Run a program as it stands, saving nothing.
    pub fn try_out(&self, p: &Principal, body: Try) -> SesResult<Tried> {
        engineer(p, "build sheets")?;
        fits(&body.program)?;
        let problems = Self::problems(&body.program);
        if problems.iter().any(|p| p.level == Level::Wrong) {
            return Ok(Tried { problems, page: None, failed: None });
        }
        let of = |i: &crate::InputDef| (i.id.clone(), body.inputs.get(&i.id).copied().unwrap_or(i.start));
        let inputs = body.program.inputs.iter().map(of).collect();
        Ok(match body.program.run("", &inputs) {
            Ok(page) => Tried { problems, page: Some(page), failed: None },
            Err(why) => Tried { problems, page: None, failed: Some(why) },
        })
    }

    fn method(&self, id: NodeRef) -> SesResult<Option<Arc<ProgramMethod>>> {
        let Some(rec) = self.graph.get_record::<ProgramRec>(&id)? else { return Ok(None) };
        let cached = || self.methods.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(m) = cached().get(&id).filter(|m| m.kept() == rec.kept as usize) {
            return Ok(Some(m.clone()));
        }
        let versions = (1..=rec.kept).map(|n| Ok(Arc::new(self.version(id, n)?.program))).collect::<SesResult<Vec<_>>>()?;
        let Some(m) = ProgramMethod::new(format!("{ID_PREFIX}{id}"), versions).map(Arc::new) else { return Ok(None) };
        cached().insert(id, m.clone());
        Ok(Some(m))
    }
}

fn fits(program: &Program) -> SesResult<()> {
    match check::too_large(program) {
        Some(why) => Err(SesError::Invalid(why)),
        None => Ok(()),
    }
}

impl MethodSource for ProgramStore {
    fn get(&self, id: &str) -> Option<Arc<dyn Method>> {
        let node = id.strip_prefix(ID_PREFIX)?.parse::<NodeRef>().ok().filter(|n| n.space == spaces::PROGRAM.id)?;
        match self.method(node) {
            Ok(m) => m.map(|m| m as Arc<dyn Method>),
            Err(e) => {
                tracing::warn!("{id} could not be read: {e}");
                None
            }
        }
    }
}

type S = State<Arc<ProgramStore>>;

pub fn router(store: Arc<ProgramStore>) -> Router {
    Router::new()
        .route("/", get(list).post(create))
        .route("/try", post(try_out))
        .route("/{id}", get(get_one).put(save).delete(delete))
        .route("/{id}/versions", get(versions).post(keep))
        .with_state(store)
}

async fn list(State(s): S, Extension(p): Extension<Principal>) -> Result<Json<Vec<ProgramRow>>, SesError> {
    blocking(s, move |st| st.list(&p)).await
}

async fn create(
    State(s): S,
    Extension(p): Extension<Principal>,
    Json(body): Json<Program>,
) -> Result<(StatusCode, Json<ProgramDto>), SesError> {
    Ok((StatusCode::CREATED, blocking(s, move |st| st.create(&p, body)).await?))
}

async fn try_out(State(s): S, Extension(p): Extension<Principal>, Json(body): Json<Try>) -> Result<Json<Tried>, SesError> {
    blocking(s, move |st| st.try_out(&p, body)).await
}

async fn get_one(State(s): S, Extension(p): Extension<Principal>, Path(id): Path<NodeRef>) -> Result<Json<ProgramDto>, SesError> {
    blocking(s, move |st| st.get(&p, id)).await
}

async fn save(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<Program>,
) -> Result<Json<ProgramDto>, SesError> {
    blocking(s, move |st| st.save(&p, id, body, expect)).await
}

async fn delete(State(s): S, Extension(p): Extension<Principal>, Path(id): Path<NodeRef>) -> Result<StatusCode, SesError> {
    let Json(()) = blocking(s, move |st| st.delete(&p, id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn versions(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
) -> Result<Json<Vec<VersionDto>>, SesError> {
    blocking(s, move |st| st.versions(&p, id)).await
}

async fn keep(
    State(s): S,
    Extension(p): Extension<Principal>,
    Path(id): Path<NodeRef>,
    Query(expect): Query<ExpectVersion>,
    Json(body): Json<Keep>,
) -> Result<Json<ProgramDto>, SesError> {
    blocking(s, move |st| st.keep(&p, id, body, expect)).await
}
