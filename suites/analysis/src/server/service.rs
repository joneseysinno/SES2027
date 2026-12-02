use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ses_check::CalcError;
use ses_ports::shared::kinds as shared_kinds;
use ses_ports::{
    ActivityLog, Endpoint, Graph, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult,
    now_ms, spaces,
};

use crate::dto::*;
use crate::kinds;

use super::seismic::{self, HttpGet, ReqwestGet};

/// What is stored in a run node.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RunRec {
    calculator: String,
    version: u32,
    title: String,
    input: Value,
    result: Value,
    author: NodeRef,
    created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated_at: Option<i64>,
    #[serde(default)]
    criteria_revision: u32,
}

const MAX_INPUT_BYTES: usize = 16 * 1024;

pub struct AnalysisService {
    pub(crate) graph: Arc<dyn Graph>,
    pub(crate) activity: Arc<dyn ActivityLog>,
    http: Arc<dyn HttpGet>,
    pub(crate) changes: Arc<dyn ses_ports::ChangeLog>,
}

impl AnalysisService {
    pub fn new(graph: Arc<dyn Graph>, activity: Arc<dyn ActivityLog>) -> Self {
        Self {
            graph,
            activity,
            http: Arc::new(ReqwestGet),
            changes: Arc::new(ses_ports::NoChanges),
        }
    }

    /// Announce saves on the server's change feed (see `ses_ports::changes`).
    pub fn with_changes(mut self, changes: Arc<dyn ses_ports::ChangeLog>) -> Self {
        self.changes = changes;
        self
    }

    pub fn calculators(&self) -> Vec<CalculatorInfo> {
        crate::registry().iter().map(|c| c.info()).collect()
    }

    /// Run a calculator, store the server's result, and tell the project.
    pub fn create_run(&self, p: &Principal, project: NodeRef, new: NewRun) -> SesResult<RunDto> {
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden(
                "Only engineers can run analyses.".into(),
            ));
        }
        self.check_project_access(p, project, true)?;

        let calc = crate::find(&new.calculator).map_err(calc_error)?;
        let input = match new.input {
            Some(v) => v,
            None => calc.blank_input(),
        };
        let size = serde_json::to_vec(&input)
            .map(|b| b.len())
            .unwrap_or(usize::MAX);
        if !input.is_object() || size > MAX_INPUT_BYTES {
            return Err(SesError::Invalid(
                "The inputs must be a small set of named values.".into(),
            ));
        }

        let criteria = self.load_criteria(project)?;
        let result = calc.evaluate(&input, &criteria).map_err(calc_error)?;

        let title = {
            let t = new.title.trim();
            if t.is_empty() {
                calc.name().to_string()
            } else if t.chars().count() > 120 {
                return Err(SesError::Invalid(
                    "Keep the title under 120 characters.".into(),
                ));
            } else {
                t.to_string()
            }
        };

        let rec = RunRec {
            calculator: calc.id().to_string(),
            version: calc.version(),
            title,
            input,
            result,
            author: p.person,
            created_at: now_ms(),
            updated_at: None,
            criteria_revision: criteria.revision,
        };
        let node = self.graph.alloc_node(spaces::ANALYSIS_RUN)?;
        let mut ops = vec![
            Op::put_json(node, &rec)?,
            Op::Link(NewEdge::new(
                kinds::ABOUT,
                vec![
                    Endpoint::new("run", node),
                    Endpoint::new("project", project),
                ],
            )),
        ];
        if let Some(criteria_node) = self.criteria_node(project)? {
            ops.push(Op::Link(NewEdge::new(
                kinds::USED,
                vec![
                    Endpoint::new("run", node),
                    Endpoint::new("criteria", criteria_node),
                ],
            )));
        }
        self.graph.apply(ops)?;
        if let Err(e) = self.activity.record(
            project,
            p.person,
            &format!("ran {}: {}", calc.name(), rec.title),
        ) {
            tracing::warn!("could not record analysis activity: {e}");
        }
        self.run_dto(node, project, &rec)
    }

    /// Re-run the calculator and overwrite the same run node.
    pub fn update_run(&self, p: &Principal, run: NodeRef, save: SaveRun) -> SesResult<RunDto> {
        self.update_run_at(p, run, save, ses_ports::ExpectVersion::default())
    }

    /// [`Self::update_run`], refused with 409 when the run is no longer at
    /// the version the caller loaded.
    pub fn update_run_at(
        &self,
        p: &Principal,
        run: NodeRef,
        save: SaveRun,
        expect: ses_ports::ExpectVersion,
    ) -> SesResult<RunDto> {
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden(
                "Only engineers can run analyses.".into(),
            ));
        }
        let (project, mut rec) = self.load_run(run)?;
        self.check_project_access(p, project, true)?;

        let calc = crate::find(&rec.calculator).map_err(calc_error)?;
        let size = serde_json::to_vec(&save.input)
            .map(|b| b.len())
            .unwrap_or(usize::MAX);
        if !save.input.is_object() || size > MAX_INPUT_BYTES {
            return Err(SesError::Invalid(
                "The inputs must be a small set of named values.".into(),
            ));
        }

        let criteria = self.load_criteria(project)?;
        let result = calc
            .evaluate(&save.input, &criteria)
            .map_err(calc_error)?;

        let title = {
            let t = save.title.trim();
            if t.is_empty() {
                calc.name().to_string()
            } else if t.chars().count() > 120 {
                return Err(SesError::Invalid(
                    "Keep the title under 120 characters.".into(),
                ));
            } else {
                t.to_string()
            }
        };

        let changed = rec.title != title || rec.input != save.input;
        // Pages save on their own every few seconds while you work. Keep one
        // history row per editing session, not one per save: snapshot the
        // prior state on the first edit after creation, or when the last save
        // is older than SESSION_GAP_MS.
        let now = now_ms();
        let new_session = match rec.updated_at {
            None => true,
            Some(last) => now - last >= crate::SESSION_GAP_MS,
        };
        let mut ops: Vec<Op> = expect.op(run).into_iter().collect();
        if changed && new_session {
            let snap = self.graph.alloc_node(spaces::ANALYSIS_REVISION)?;
            ops.push(Op::put_json(snap, &rec)?);
            ops.push(Op::Link(NewEdge::new(
                kinds::HISTORY,
                vec![
                    Endpoint::new("run", run),
                    Endpoint::new("revision", snap),
                ],
            )));
        }

        rec.version = calc.version();
        rec.title = title;
        rec.input = save.input;
        rec.result = result;
        rec.updated_at = Some(now);
        rec.criteria_revision = criteria.revision;

        ops.push(Op::put_json(run, &rec)?);
        // Point the run at the project's current criteria snapshot.
        for edge in self.graph.edges_at(&run, Some(kinds::USED))? {
            ops.push(Op::Unlink(edge.id));
        }
        if let Some(criteria_node) = self.criteria_node(project)? {
            ops.push(Op::Link(NewEdge::new(
                kinds::USED,
                vec![
                    Endpoint::new("run", run),
                    Endpoint::new("criteria", criteria_node),
                ],
            )));
        }
        self.graph.apply(ops)?;
        let dto = self.run_dto(run, project, &rec)?;
        self.changes.changed(&crate::keys::run(run), dto.revision);
        Ok(dto)
    }

    /// Remove a run from the project and erase its node and history.
    pub fn delete_run(&self, p: &Principal, run: NodeRef) -> SesResult<()> {
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden(
                "Only engineers can delete analyses.".into(),
            ));
        }
        let (project, rec) = self.load_run(run)?;
        self.check_project_access(p, project, true)?;

        let mut ops: Vec<Op> = Vec::new();
        for edge in self.graph.edges_at(&run, Some(kinds::HISTORY))? {
            if let Some(rev) = edge.role("revision") {
                for e in self.graph.edges_at(&rev, None)? {
                    ops.push(Op::Unlink(e.id));
                }
                ops.push(Op::Delete { node: rev });
            }
        }
        for edge in self.graph.edges_at(&run, None)? {
            ops.push(Op::Unlink(edge.id));
        }
        ops.push(Op::Delete { node: run });
        self.graph.apply(ops)?;
        if let Err(e) = self.activity.record(
            project,
            p.person,
            &format!("deleted {}: {}", rec.calculator, rec.title),
        ) {
            tracing::warn!("could not record analysis activity: {e}");
        }
        Ok(())
    }

    /// Prior saves of a run, newest first.
    pub fn list_run_history(
        &self,
        p: &Principal,
        run: NodeRef,
    ) -> SesResult<Vec<HistoryEntryDto>> {
        let (project, _) = self.load_run(run)?;
        self.check_project_access(p, project, false)?;
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&run, Some(kinds::HISTORY))? {
            let Some(rev) = edge.role("revision") else {
                continue;
            };
            let Some(rec) = self.graph.get_json::<RunRec>(&rev)? else {
                continue;
            };
            out.push(HistoryEntryDto {
                id: rev,
                title: rec.title.clone(),
                saved_at: rec.updated_at.unwrap_or(rec.created_at),
                input: rec.input,
            });
        }
        out.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(b.id.cmp(&a.id)));
        Ok(out)
    }

    pub fn list_runs(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<RunDto>> {
        self.check_project_access(p, project, false)?;
        let mut out = Vec::new();
        for edge in self.graph.edges_at(&project, Some(kinds::ABOUT))? {
            let Some(run) = edge.role("run") else {
                continue;
            };
            if let Some(rec) = self.graph.get_json::<RunRec>(&run)? {
                out.push(self.run_dto(run, project, &rec)?);
            }
        }
        out.sort_by(|a, b| {
            let a_t = a.updated_at.unwrap_or(a.created_at);
            let b_t = b.updated_at.unwrap_or(b.created_at);
            b_t.cmp(&a_t).then(b.id.cmp(&a.id))
        });
        Ok(out)
    }

    pub fn get_run(&self, p: &Principal, run: NodeRef) -> SesResult<RunDto> {
        let (project, rec) = self.load_run(run)?;
        self.check_project_access(p, project, false)?;
        self.run_dto(run, project, &rec)
    }

    fn run_dto(&self, id: NodeRef, project: NodeRef, rec: &RunRec) -> SesResult<RunDto> {
        let mut dto = to_dto(id, project, rec);
        dto.revision = self.graph.version(&id)?;
        Ok(dto)
    }

    fn load_run(&self, run: NodeRef) -> SesResult<(NodeRef, RunRec)> {
        if run.space != spaces::ANALYSIS_RUN.id {
            return Err(SesError::NotFound("That run does not exist.".into()));
        }
        let rec: RunRec = self
            .graph
            .get_json(&run)?
            .ok_or_else(|| SesError::NotFound("That run does not exist.".into()))?;
        let project = self
            .graph
            .edges_at(&run, Some(kinds::ABOUT))?
            .iter()
            .find_map(|e| e.role("project"))
            .ok_or_else(|| SesError::Internal("run has no project".into()))?;
        Ok((project, rec))
    }

    pub fn seismic_lookup(
        &self,
        p: &Principal,
        req: SeismicLookupRequest,
    ) -> SesResult<SeismicLookupResponse> {
        if !p.can_run_analysis() {
            return Err(SesError::Forbidden(
                "Only engineers can look up seismic values.".into(),
            ));
        }
        seismic::lookup(self.http.as_ref(), &req)
    }

    /// Admins may do anything. Accountants and billing staff may read every
    /// project. Everyone else needs to be on the project.
    pub(crate) fn check_project_access(
        &self,
        p: &Principal,
        project: NodeRef,
        writing: bool,
    ) -> SesResult<()> {
        if project.space != spaces::PROJECT.id || self.graph.get(&project)?.is_none() {
            return Err(SesError::NotFound("That project does not exist.".into()));
        }
        if p.is_admin() || (!writing && p.sees_all_projects()) {
            return Ok(());
        }
        let member = self
            .graph
            .edges_at(&project, Some(shared_kinds::MEMBER))?
            .iter()
            .any(|e| e.role("person") == Some(p.person));
        if member {
            Ok(())
        } else {
            Err(SesError::Forbidden("You are not on that project.".into()))
        }
    }
}

fn to_dto(id: NodeRef, project: NodeRef, rec: &RunRec) -> RunDto {
    let name = crate::find(&rec.calculator)
        .map(|c| c.name().to_string())
        .unwrap_or_else(|_| rec.calculator.clone());
    RunDto {
        id,
        project,
        calculator: rec.calculator.clone(),
        calculator_name: name,
        version: rec.version,
        title: rec.title.clone(),
        input: rec.input.clone(),
        result: rec.result.clone(),
        author: rec.author,
        created_at: rec.created_at,
        updated_at: rec.updated_at,
        criteria_revision: rec.criteria_revision,
        revision: 0,
    }
}

fn calc_error(e: CalcError) -> SesError {
    match e {
        CalcError::Unknown(id) => SesError::NotFound(format!("There is no calculator '{id}'.")),
        CalcError::Invalid(m) => SesError::Invalid(m),
    }
}
