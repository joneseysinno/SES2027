use std::sync::Arc;

use ses_calc_store::CalcStore;
use ses_calc::Registry;
use ses_calc_store::dto::{CalcNodeDto, NewNode, SaveNode};
use ses_ports::{ActivityLog, Graph, NoShape, NoSystems, NodeRef, Principal, SesError, SesResult, ShapeSource, SystemSource};

use crate::dto::*;

use super::seismic::{self, HttpGet, ReqwestGet};

/// A calc as its sheet opens it. A page only knows the inputs of today's
/// method, so a calc waiting on an upgrade is sent with its inputs migrated;
/// sent as stored, the page could not read them and showed a blank sheet
/// with a passing result. The node itself keeps what was saved until the
/// upgrade is accepted.
pub(crate) fn opened(registry: &Registry, mut node: CalcNodeDto) -> RunDto {
    if node.needs_upgrade
        && let Some(m) = registry.get(&node.method)
        && let Ok(input) = m.migrate(node.method_version, node.input.clone())
    {
        node.exprs = m.migrate_exprs(node.method_version, &node.input, std::mem::take(&mut node.exprs));
        node.input = input;
    }
    node.into()
}

/// The analysis suite's server side. Runs are calc nodes: every run
/// endpoint forwards to the shared [`CalcStore`], so another suite can show
/// the same calculations without going through this one.
pub struct AnalysisService {
    pub(crate) graph: Arc<dyn Graph>,
    pub(crate) activity: Arc<dyn ActivityLog>,
    pub(crate) http: Arc<dyn HttpGet>,
    pub(crate) calcs: Arc<CalcStore>,
    /// The drawn model's bearing and lateral systems (ADR 0144).
    pub(crate) systems: Arc<dyn SystemSource>,
    /// The roofs, walls and floors drawn in the 3D model (ADR 0218).
    pub(crate) shapes: Arc<dyn ShapeSource>,
    /// Code library ids (quantities), seeded into the graph on first use.
    library: ses_codes::LibraryCache,
}

impl AnalysisService {
    pub fn new(
        graph: Arc<dyn Graph>,
        activity: Arc<dyn ActivityLog>,
        calcs: Arc<CalcStore>,
    ) -> Self {
        Self {
            graph,
            activity,
            http: Arc::new(ReqwestGet),
            calcs,
            systems: Arc::new(NoSystems),
            shapes: Arc::new(NoShape),
            library: ses_codes::LibraryCache::default(),
        }
    }

    /// The code library index. Seeds the library into the graph once per
    /// process (idempotent: unchanged definitions write nothing).
    pub(crate) fn library(&self) -> SesResult<Arc<ses_codes::LibraryIndex>> {
        Ok(self.library.get(self.graph.as_ref())?)
    }

    /// Read the project's systems from the suite that draws them.
    pub fn with_systems(mut self, systems: Arc<dyn SystemSource>) -> Self {
        self.systems = systems;
        self
    }

    /// Read what is drawn from the suite that draws it.
    pub fn with_shapes(mut self, shapes: Arc<dyn ShapeSource>) -> Self {
        self.shapes = shapes;
        self
    }

    /// Talk to the outside services (geocoder, USGS) through `http`.
    /// Tests pass a stub.
    pub fn with_http(mut self, http: Arc<dyn HttpGet>) -> Self {
        self.http = http;
        self
    }


    pub fn calculators(&self) -> Vec<CalculatorInfo> {
        self.calcs.methods()
    }

    /// Run a method for a project and keep it as a calc node.
    pub fn create_run(&self, p: &Principal, project: NodeRef, new: NewRun) -> SesResult<RunDto> {
        let node = NewNode {
            method: new.calculator,
            title: new.title,
            input: new.input,
            exprs: new.exprs,
            copy_of: new.copy_of,
            links: None,
        };
        let run = self.calcs.create(p, project, node).map(|n| self.run_dto(n))?;
        self.calcs.changed(p, project);
        Ok(run)
    }

    /// Re-run the method and overwrite the same node.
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
        let body = SaveNode {
            title: save.title,
            input: save.input,
            exprs: save.exprs,
        };
        let run = self.calcs.save(p, run, body, expect).map(|n| self.run_dto(n))?;
        // What reads this sheet's results follows.
        self.calcs.changed(p, run.project);
        Ok(run)
    }

    pub fn delete_run(&self, p: &Principal, run: NodeRef) -> SesResult<()> {
        let project = self.calcs.project_of_calc(run)?;
        self.calcs.delete(p, run)?;
        self.calcs.changed(p, project);
        Ok(())
    }

    /// Prior saves of a run, newest first.
    pub fn list_run_history(&self, p: &Principal, run: NodeRef) -> SesResult<Vec<HistoryEntryDto>> {
        let method = self.calcs.get(p, run)?.method;
        Ok(self
            .calcs
            .history(p, run)?
            .into_iter()
            .map(|mut h| {
                if let (Some(m), Some(from)) = (self.calcs.registry().get(&method), h.method_version)
                    && from.major < m.version().major
                    && let Ok(input) = m.migrate(from, h.input.clone())
                {
                    h.input = input;
                }
                h.into()
            })
            .collect())
    }

    pub fn list_runs(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<RunDto>> {
        Ok(self
            .calcs
            .list(p, project)?
            .into_iter()
            .map(|n| self.run_dto(n))
            .collect())
    }

    pub fn get_run(&self, p: &Principal, run: NodeRef) -> SesResult<RunDto> {
        self.calcs.get(p, run).map(|n| self.run_dto(n))
    }

    fn run_dto(&self, node: CalcNodeDto) -> RunDto {
        opened(self.calcs.registry(), node)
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

    pub(crate) fn check_project_access(
        &self,
        p: &Principal,
        project: NodeRef,
        writing: bool,
    ) -> SesResult<()> {
        ses_calc_store::check_project_access(self.graph.as_ref(), p, project, writing)
    }
}
