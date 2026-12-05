use std::sync::Arc;

use ses_calc_store::CalcStore;
use ses_calc_store::dto::{NewNode, SaveNode};
use ses_ports::{ActivityLog, Graph, NodeRef, Principal, SesError, SesResult};

use crate::dto::*;

use super::seismic::{self, HttpGet, ReqwestGet};

/// The analysis suite's server side. Runs are calc nodes: every run
/// endpoint forwards to the shared [`CalcStore`], so another suite can show
/// the same calculations without going through this one.
pub struct AnalysisService {
    pub(crate) graph: Arc<dyn Graph>,
    pub(crate) activity: Arc<dyn ActivityLog>,
    pub(crate) http: Arc<dyn HttpGet>,
    pub(crate) changes: Arc<dyn ses_ports::ChangeLog>,
    pub(crate) calcs: Arc<CalcStore>,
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
            changes: Arc::new(ses_ports::NoChanges),
            calcs,
            library: ses_codes::LibraryCache::default(),
        }
    }

    /// The code library index. Seeds the library into the graph once per
    /// process (idempotent: unchanged definitions write nothing).
    pub(crate) fn library(&self) -> SesResult<Arc<ses_codes::LibraryIndex>> {
        Ok(self.library.get(self.graph.as_ref())?)
    }

    /// Talk to the outside services (geocoder, USGS) through `http`.
    /// Tests pass a stub.
    pub fn with_http(mut self, http: Arc<dyn HttpGet>) -> Self {
        self.http = http;
        self
    }

    /// Announce saves on the server's change feed (see `ses_ports::changes`).
    pub fn with_changes(mut self, changes: Arc<dyn ses_ports::ChangeLog>) -> Self {
        self.changes = changes;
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
            links: None,
        };
        self.calcs.create(p, project, node).map(RunDto::from)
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
        };
        self.calcs.save(p, run, body, expect).map(RunDto::from)
    }

    pub fn delete_run(&self, p: &Principal, run: NodeRef) -> SesResult<()> {
        self.calcs.delete(p, run)
    }

    /// Prior saves of a run, newest first.
    pub fn list_run_history(&self, p: &Principal, run: NodeRef) -> SesResult<Vec<HistoryEntryDto>> {
        Ok(self
            .calcs
            .history(p, run)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn list_runs(&self, p: &Principal, project: NodeRef) -> SesResult<Vec<RunDto>> {
        Ok(self
            .calcs
            .list(p, project)?
            .into_iter()
            .map(RunDto::from)
            .collect())
    }

    pub fn get_run(&self, p: &Principal, run: NodeRef) -> SesResult<RunDto> {
        self.calcs.get(p, run).map(RunDto::from)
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
